//! Hosting for other players: the session secret, opening the game to
//! friends (asking the router to open the port on a worker thread), and
//! what the host can tell them.
//!
//! A solo game is a host that is [`HostReachability::Closed`]: it never
//! asks the router for anything. Opening it, at start ([`HostOptions::open`])
//! or later ([`HostLink::open`], [`HostRequest::Open`]), needs no restart.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bevy::prelude::*;
use portmap::{AddressKind, Event as MapEvent, Keeper, MapRequest, Mapping, Outcome};

use crate::joincode::{JoinCode, SessionSecret};

/// How a host is offered to other players. Insert it before the app starts;
/// `NetPlugin` adds the default, a closed (solo) game.
#[derive(Resource, Clone, Debug)]
pub struct HostOptions {
    /// Open to other players from the start: work out a join code and log
    /// it, asking the router to open the port unless `portmap` is off.
    pub open: bool,
    /// When open, ask the router to open the port (UPnP, NAT-PMP or PCP).
    /// `--no-portmap` turns it off.
    pub portmap: bool,
    /// The address friends reach this host at, when it is known without
    /// asking the router: a rented server's, or a port forwarded by hand.
    /// Its port 0 means the listening port.
    pub public_address: Option<SocketAddr>,
    /// How to ask the router; tests point it at a fake one.
    pub portmap_config: portmap::Config,
    /// The lease to ask the router for. It is renewed at half-life.
    pub lease: Duration,
    /// The session secret, a fresh random one when `None`.
    pub secret: Option<SessionSecret>,
}

impl Default for HostOptions {
    fn default() -> Self {
        Self {
            open: false,
            portmap: true,
            public_address: None,
            portmap_config: portmap::Config::default(),
            lease: portmap::DEFAULT_LEASE,
            secret: None,
        }
    }
}

/// Reads a `--public-address` value: an IP address, with or without a
/// port (without, the listening port). Names are not looked up.
pub fn parse_public_address(text: &str) -> Result<SocketAddr, String> {
    let text = text.trim();
    if let Ok(addr) = text.parse::<SocketAddr>() {
        return Ok(addr);
    }
    if let Ok(ip) = text.parse::<IpAddr>() {
        return Ok(SocketAddr::new(ip, 0));
    }
    Err(format!(
        "`{text}` is not an IP address, such as 203.0.113.7 or 203.0.113.7:7777"
    ))
}

/// Asks a running host to open to friends or close again. Server-side; a
/// host's own client uses [`HostLink`] instead, since it is another app.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostRequest {
    Open,
    Close,
}

/// How the address in an open host's internet code was found.
#[derive(Clone, Debug)]
pub enum Via {
    /// The router opened the port.
    Router(Mapping),
    /// Given with [`HostOptions::public_address`] (`--public-address`).
    Configured,
    /// This machine's own network address is a public one.
    Interface,
}

/// Who can reach this host. On the server, and mirrored in [`HostLink`]
/// for the host's own client.
#[derive(Resource, Clone, Debug, Default)]
pub enum HostReachability {
    /// Only players on this computer: a solo game. The router has not been
    /// asked for anything.
    #[default]
    Closed,
    /// Open to players on this network; the router was not asked
    /// (`--no-portmap`) and no internet address was given.
    LanOnly { port: u16 },
    /// Asking the router to open the port.
    Asking { port: u16 },
    /// Friends on the internet can join at `address`.
    Open { address: SocketAddr, via: Via },
    /// Players on this network can join, the internet cannot: `outcome`
    /// says why (not reachable behind another router, no router support,
    /// refused, timed out).
    Unreachable(Outcome),
    /// The router stopped renewing the port, so friends cannot join right
    /// now. Asked again every 30 seconds.
    Lost {
        port: u16,
        failure: portmap::Failure,
    },
}

impl HostReachability {
    /// Open to anyone but this computer's own players.
    pub fn is_open(&self) -> bool {
        !matches!(self, HostReachability::Closed)
    }

    /// Where friends on the internet can join, only when they can.
    pub fn internet_address(&self) -> Option<SocketAddr> {
        match self {
            HostReachability::Open { address, .. } => Some(*address),
            _ => None,
        }
    }

    /// What is going on, in one plain sentence for the player.
    pub fn summary(&self) -> String {
        match self {
            HostReachability::Closed => "Only you can play: the game is not open to others.".into(),
            HostReachability::LanOnly { .. } => {
                "Players on your own network can join. Your router was not asked to open a port."
                    .into()
            }
            HostReachability::Asking { port } => {
                format!("Asking your router to open port {port}...")
            }
            HostReachability::Open { via, .. } => match via {
                Via::Router(mapping) => Outcome::Mapped(mapping.clone()).summary(),
                Via::Configured => {
                    "Friends can join over the internet at the address you gave.".into()
                }
                Via::Interface => {
                    "This computer has its own internet address, so friends can join directly."
                        .into()
                }
            },
            HostReachability::Unreachable(outcome) => outcome.summary(),
            HostReachability::Lost { .. } => {
                "Your router stopped keeping the port open, so friends can't join right now."
                    .into()
            }
        }
    }

    /// What the player can do, when there is something.
    pub fn next_step(&self) -> Option<String> {
        match self {
            HostReachability::Closed | HostReachability::Asking { .. } => None,
            HostReachability::LanOnly { port } => Some(format!(
                "To let friends join over the internet, open UDP port {port} to this computer in \
                 your router's settings and give your internet address, or let the game ask the \
                 router."
            )),
            HostReachability::Open { via, .. } => Some(match via {
                Via::Router(_) | Via::Interface => "Send your friends the join code.".into(),
                Via::Configured => "Send your friends the join code. If they can't connect, check \
                    the port is open to this computer."
                    .into(),
            }),
            HostReachability::Unreachable(outcome) => Some(format!(
                "{} Players on your own network can still join with the code.",
                outcome.next_step()
            )),
            HostReachability::Lost { port, .. } => Some(format!(
                "The game keeps asking. If it doesn't come back, restart the router or open UDP \
                 port {port} to this computer in its settings."
            )),
        }
    }
}

/// The host's session: its secret and where it listens. Server-side.
#[derive(Resource, Clone, Debug)]
pub struct HostSession {
    pub secret: SessionSecret,
    /// The UDP port the server listens on.
    pub port: u16,
}

impl HostSession {
    /// A code for reaching this host at `addr`.
    pub fn code_for(&self, addr: SocketAddr) -> JoinCode {
        JoinCode::udp(addr, self.secret)
    }

    /// A code for this computer only.
    pub fn loopback_code(&self) -> JoinCode {
        self.code_for(SocketAddr::new(Ipv4Addr::LOCALHOST.into(), self.port))
    }

    /// A code for players on this network, when it has one.
    pub fn lan_code(&self) -> Option<JoinCode> {
        portmap::lan_ipv4().map(|ip| self.code_for(SocketAddr::new(ip.into(), self.port)))
    }
}

/// What a host's own client sees of hosting, and how it asks to open or
/// close: shared between the server app and the client app in one
/// process. The client app of a game hosted in-process gets it as a
/// resource; other clients do not have it.
#[derive(Resource, Clone)]
pub struct HostLink {
    inner: Arc<LinkInner>,
}

struct LinkInner {
    secret: SessionSecret,
    port: u16,
    state: Mutex<LinkState>,
}

#[derive(Default)]
struct LinkState {
    reachability: HostReachability,
    lan_code: Option<JoinCode>,
    internet_code: Option<JoinCode>,
    requests: Vec<HostRequest>,
    version: u64,
}

impl HostLink {
    fn new(session: &HostSession) -> Self {
        Self {
            inner: Arc::new(LinkInner {
                secret: session.secret,
                port: session.port,
                state: Mutex::default(),
            }),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, LinkState> {
        self.inner.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(crate) fn secret(&self) -> SessionSecret {
        self.inner.secret
    }

    /// The UDP port the host listens on.
    pub fn port(&self) -> u16 {
        self.inner.port
    }

    /// Who can reach the host now.
    pub fn reachability(&self) -> HostReachability {
        self.state().reachability.clone()
    }

    /// The code to show friends: the internet one when the internet can
    /// reach the host, else the one for this network. `None` while closed.
    pub fn join_code(&self) -> Option<JoinCode> {
        let state = self.state();
        if !state.reachability.is_open() {
            return None;
        }
        state.internet_code.or(state.lan_code)
    }

    /// The code for players on this network, while open.
    pub fn lan_code(&self) -> Option<JoinCode> {
        let state = self.state();
        state.reachability.is_open().then_some(state.lan_code).flatten()
    }

    /// The code for friends on the internet, only when it would work.
    pub fn internet_code(&self) -> Option<JoinCode> {
        self.state().internet_code
    }

    /// Goes up on every change, for a UI to notice one cheaply.
    pub fn version(&self) -> u64 {
        self.state().version
    }

    /// Opens the game to friends: asks the router unless that is turned
    /// off. Again after a failure, it asks again.
    pub fn open(&self) {
        self.state().requests.push(HostRequest::Open);
    }

    /// Closes the game to others and removes the router's mapping.
    /// Players already in stay connected.
    pub fn close(&self) {
        self.state().requests.push(HostRequest::Close);
    }

    fn take_requests(&self) -> Vec<HostRequest> {
        std::mem::take(&mut self.state().requests)
    }

    fn publish(&self, reachability: &HostReachability, lan: Option<JoinCode>, internet: Option<JoinCode>) {
        let mut state = self.state();
        state.reachability = reachability.clone();
        state.lan_code = lan;
        state.internet_code = internet;
        state.version += 1;
    }
}

impl std::fmt::Debug for HostLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostLink").field("port", &self.inner.port).finish_non_exhaustive()
    }
}

/// Hosts running in this process, by port: how an in-process client (the
/// game's own, or a test's) learns the secret without it ever being shown.
static LOCAL_HOSTS: Mutex<Vec<(u16, HostLink)>> = Mutex::new(Vec::new());

/// The host running in this process on `port`, if any.
pub fn local_host(port: u16) -> Option<HostLink> {
    LOCAL_HOSTS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .iter()
        .rev()
        .find(|(p, _)| *p == port)
        .map(|(_, link)| link.clone())
}

/// Keeps a host listed in [`local_host`] while its app lives.
#[derive(Resource)]
pub(crate) struct LocalRegistration(HostLink);

impl LocalRegistration {
    pub(crate) fn new(link: HostLink) -> Self {
        LOCAL_HOSTS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push((link.port(), link.clone()));
        Self(link)
    }
}

impl Drop for LocalRegistration {
    fn drop(&mut self) {
        let mut hosts = LOCAL_HOSTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        hosts.retain(|(_, link)| !Arc::ptr_eq(&link.inner, &self.0.inner));
    }
}

/// The thread holding the router's mapping. Dropping it (the app ending)
/// removes the mapping and waits for that; [`PortmapWorker::close`] does
/// not wait, for closing while the game runs.
#[derive(Resource)]
pub(crate) struct PortmapWorker(Mutex<Option<Keeper>>);

impl PortmapWorker {
    fn close(&self) {
        if let Some(keeper) = self.0.lock().unwrap_or_else(|p| p.into_inner()).take() {
            keeper.close();
        }
    }
}

/// Sets up a hosted session. Called from the transport's startup.
pub(crate) fn start_session(commands: &mut Commands, port: u16, secret: SessionSecret, open: bool) {
    let session = HostSession { secret, port };
    let link = HostLink::new(&session);
    commands.insert_resource(LocalRegistration::new(link.clone()));
    commands.insert_resource(link);
    commands.insert_resource(session);
    commands.insert_resource(HostReachability::Closed);
    if open {
        commands.write_message(HostRequest::Open);
    }
}

/// Opens and closes on request, from messages and from the host's client.
pub(crate) fn handle_requests(
    mut commands: Commands,
    mut requests: MessageReader<HostRequest>,
    link: Option<Res<HostLink>>,
    session: Option<Res<HostSession>>,
    options: Res<HostOptions>,
    mut reachability: ResMut<HostReachability>,
    worker: Option<Res<PortmapWorker>>,
) {
    let mut all: Vec<HostRequest> = requests.read().copied().collect();
    if let Some(link) = &link {
        all.extend(link.take_requests());
    }
    let Some(session) = session else {
        return;
    };
    for request in all {
        match request {
            HostRequest::Open => {
                let retry = matches!(
                    *reachability,
                    HostReachability::Unreachable(_) | HostReachability::Lost { .. }
                );
                if reachability.is_open() && !retry {
                    continue;
                }
                // Asking again replaces the old worker, without waiting
                // for it to remove its mapping.
                if let Some(worker) = &worker {
                    worker.close();
                }
                *reachability = open(&mut commands, &session, &options);
            }
            HostRequest::Close => {
                if !reachability.is_open() {
                    continue;
                }
                if let Some(worker) = &worker {
                    worker.close();
                }
                commands.remove_resource::<PortmapWorker>();
                *reachability = HostReachability::Closed;
                info!("hosting: closed to other players; players already in stay");
            }
        }
    }
}

fn open(commands: &mut Commands, session: &HostSession, options: &HostOptions) -> HostReachability {
    if let Some(mut address) = options.public_address {
        if address.port() == 0 {
            address.set_port(session.port);
        }
        return HostReachability::Open {
            address,
            via: Via::Configured,
        };
    }
    if options.portmap {
        let request = MapRequest {
            lease: options.lease,
            ..MapRequest::udp(session.port)
        };
        return match Keeper::start(request, options.portmap_config.clone()) {
            Ok(keeper) => {
                commands.insert_resource(PortmapWorker(Mutex::new(Some(keeper))));
                HostReachability::Asking { port: session.port }
            }
            Err(err) => {
                error!("hosting: cannot start the port mapping thread: {err}");
                HostReachability::LanOnly { port: session.port }
            }
        };
    }
    match portmap::lan_ipv4() {
        Some(ip) if portmap::classify(ip.into()) == AddressKind::Public => HostReachability::Open {
            address: SocketAddr::new(ip.into(), session.port),
            via: Via::Interface,
        },
        _ => HostReachability::LanOnly { port: session.port },
    }
}

/// Reads what the mapping thread reports.
pub(crate) fn poll_portmap(
    worker: Option<Res<PortmapWorker>>,
    mut reachability: ResMut<HostReachability>,
) {
    let Some(worker) = worker else {
        return;
    };
    let keeper = worker.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(keeper) = keeper.as_ref() else {
        return;
    };
    while let Some(event) = keeper.poll() {
        match event {
            MapEvent::Outcome(outcome) => {
                info!("hosting: {}", outcome.detail());
                *reachability = match outcome {
                    Outcome::Mapped(mapping) => match mapping.external() {
                        Some(address) => HostReachability::Open {
                            address,
                            via: Via::Router(mapping),
                        },
                        None => HostReachability::Unreachable(Outcome::NotReachable {
                            mapping,
                            kind: AddressKind::Unknown,
                        }),
                    },
                    other => HostReachability::Unreachable(other),
                };
            }
            MapEvent::Renewed(mapping) => {
                debug!("hosting: router renewed port {}", mapping.external_port);
                // Past change detection: nothing friends see changed.
                if let HostReachability::Open {
                    via: Via::Router(held),
                    ..
                } = reachability.bypass_change_detection()
                {
                    *held = mapping;
                }
            }
            MapEvent::RenewFailed { failure, remaining } => {
                warn!(
                    "hosting: renewing the port failed ({failure}); {} left on the lease, retrying",
                    remaining
                        .map(|left| format!("{} s", left.as_secs()))
                        .unwrap_or("no limit".into())
                );
            }
            MapEvent::Lost { port, failure } => {
                *reachability = HostReachability::Lost { port, failure };
            }
            MapEvent::Removed(Ok(())) => info!("hosting: the router closed the port again"),
            MapEvent::Removed(Err(failure)) => warn!(
                "hosting: could not remove the port mapping ({failure}); the router drops it when \
                 the lease ends"
            ),
        }
    }
}

/// Logs each change, and mirrors it into the [`HostLink`].
pub(crate) fn publish(
    reachability: Res<HostReachability>,
    session: Option<Res<HostSession>>,
    link: Option<Res<HostLink>>,
    mut was_open: Local<bool>,
) {
    if !reachability.is_changed() {
        return;
    }
    let Some(session) = session else {
        return;
    };
    let lan = reachability.is_open().then(|| session.lan_code()).flatten();
    let internet = reachability.internet_address().map(|addr| session.code_for(addr));
    if let Some(link) = &link {
        link.publish(&reachability, lan, internet);
    }
    log_change(&reachability, lan, internet, *was_open);
    *was_open = reachability.is_open();
}

fn log_change(
    reachability: &HostReachability,
    lan: Option<JoinCode>,
    internet: Option<JoinCode>,
    was_open: bool,
) {
    let next = reachability.next_step();
    let lan_line = || match lan {
        Some(code) => info!("hosting: players on your own network can join with: {code}"),
        None => warn!("hosting: this computer has no network address, so only it can join"),
    };
    match reachability {
        HostReachability::Closed => {
            if was_open {
                info!("hosting: {}", reachability.summary());
            }
        }
        HostReachability::Asking { .. } => info!("hosting: {}", reachability.summary()),
        HostReachability::Open { address, .. } => {
            info!("hosting: {}", reachability.summary());
            info!(
                "hosting: friends can join at {} with this code: {}",
                masked_addr(*address),
                internet.map(|c| c.to_string()).unwrap_or_default()
            );
            if let Some(next) = next {
                info!("hosting: {next}");
            }
        }
        HostReachability::LanOnly { .. } => {
            info!("hosting: {}", reachability.summary());
            lan_line();
            if let Some(next) = next {
                info!("hosting: {next}");
            }
        }
        HostReachability::Unreachable(_) | HostReachability::Lost { .. } => {
            warn!("hosting: {}", reachability.summary());
            if let Some(next) = next {
                warn!("hosting: {next}");
            }
            warn!("hosting: there is no internet join code that would work");
            lan_line();
        }
    }
}

/// An address with only its first octet shown, for logs people paste.
fn masked_addr(addr: SocketAddr) -> String {
    match addr.ip() {
        ip @ IpAddr::V4(v4) if v4.is_loopback() => format!("{ip}:{}", addr.port()),
        ip => format!("{}:{}", portmap::masked(ip), addr.port()),
    }
}
