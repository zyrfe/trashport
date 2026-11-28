//! Networking: replicon over renet, hosting, joining and players.
//!
//! Every app (dedicated server, in-process host, joining client, tests) adds
//! the same plugins in the same order, so replicon's registrations match. The
//! [`Role`] decides which systems run: authoritative systems are gated with
//! [`is_server`], presentation systems with [`is_client`].
//!
//! Singleplayer is a host with one client. `cargo run -p game` starts the
//! server app on a thread and connects its own client over UDP, on the same
//! path a remote player uses.
//!
//! Every connection is authenticated: netcode's secure mode, keyed by a
//! per-session [`SessionSecret`]. A client that knows the secret mints its
//! own connect token, so no matchmaking service is involved. A remote
//! player gets the secret in a [`JoinCode`]; a client in the same process
//! as its host (the game's own, tests) finds it with [`local_host`]. Solo
//! play goes the same way with a secret nobody is shown.
//!
//! Opening a host to friends, and asking the router to open its port, is in
//! [`hosting`]: see [`HostOptions`], [`HostReachability`] and [`HostLink`].

pub mod hosting;
pub mod joincode;

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::time::SystemTime;

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy_replicon::prelude::*;
use bevy_replicon::shared::backend::connected_client::NetworkId;
use bevy_replicon_renet::{
    RenetChannelsExt, RepliconRenetPlugins,
    netcode::{
        ClientAuthentication, ConnectToken, NetcodeDisconnectReason, NetcodeServerTransport,
        ServerAuthentication, ServerConfig, generate_random_bytes,
    },
    renet::ConnectionConfig,
};
use protocol::feedback::CommandRejected;
use protocol::players::{MAX_PLAYERS, Player, PlayerId};

pub use bevy_replicon_renet::netcode::NetcodeClientTransport;
pub use bevy_replicon_renet::{RenetClient, RenetServer};
pub use hosting::{
    HostLink, HostOptions, HostReachability, HostRequest, HostSession, Via, local_host,
    parse_public_address,
};
pub use joincode::{HostRoute, JoinCode, JoinCodeError, SessionSecret};
pub use portmap;

/// Default UDP port for hosting.
pub const DEFAULT_PORT: u16 = 7777;

/// Netcode protocol id. Change it when the wire format changes incompatibly,
/// so old clients are refused at the transport instead of failing later.
/// Join codes carry a 16-bit fold of it, so a code from another build is
/// refused by name before anything is sent ([`JoinCodeError::OtherBuild`]).
pub const PROTOCOL_ID: u64 = 0x5452_4153_4850_0000;

/// How long a client's self-made connect token is good for. The host checks
/// it against its own clock, so this is also how far behind a client's
/// clock may be. Tokens are useless without the session secret, so a long
/// window costs nothing.
const TOKEN_EXPIRE_SECS: u64 = 24 * 60 * 60;

/// Seconds without a packet before netcode gives up, connecting or connected.
const TIMEOUT_SECS: i32 = 15;

/// Netcode checks that a token names one of the server's public addresses.
/// The session key already binds a token to this host, and a host behind a
/// router does not know every address it is reached at (the router's
/// outside one is found later), so both sides name this fixed placeholder
/// inside the token instead. Nothing is ever sent to it: the client dials
/// the address in the token's public part, set separately.
const SESSION_HOST: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0);

/// How this app takes part in the game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetMode {
    /// Authoritative server listening on a UDP port. Port 0 picks a free one;
    /// see [`ListenAddr`]. Whether others can join is [`HostOptions`].
    Host { port: u16 },
    /// Client joining a host running in this same process, by its local
    /// address: the game's own client, and tests. It finds the session
    /// secret with [`local_host`]; a host elsewhere needs [`NetMode::Connect`].
    Join { addr: SocketAddr },
    /// Client joining any host with its join code.
    Connect(JoinCode),
    /// Authoritative with no transport. For headless tests and tools.
    Offline,
    /// Client with no transport. Tests connect it by hand with
    /// `bevy_replicon::test_app::ServerTestAppExt`.
    TestClient,
}

impl NetMode {
    pub fn role(&self) -> Role {
        match self {
            NetMode::Host { .. } | NetMode::Offline => Role::Server,
            NetMode::Join { .. } | NetMode::Connect(_) | NetMode::TestClient => Role::Client,
        }
    }
}

/// Whether this app owns the simulation.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Runs the simulation and validates commands.
    Server,
    /// Sends commands and shows replicated state.
    Client,
}

/// Run condition: this app is authoritative.
pub fn is_server(role: Option<Res<Role>>) -> bool {
    role.is_some_and(|role| *role == Role::Server)
}

/// Run condition: this app is a client.
pub fn is_client(role: Option<Res<Role>>) -> bool {
    role.is_some_and(|role| *role == Role::Client)
}

/// The mode the app was started with.
#[derive(Resource, Clone, Debug)]
pub struct NetSettings {
    pub mode: NetMode,
}

/// The address the server is listening on, once it is up: loopback and the
/// real port.
#[derive(Resource, Clone, Copy, Debug)]
pub struct ListenAddr(pub SocketAddr);

/// The transport id of this client. Matches [`Player::net_id`].
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct LocalNetId(pub u64);

/// This client's own player entity, once the server has replicated it.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct LocalPlayer {
    pub entity: Option<Entity>,
    pub id: Option<PlayerId>,
}

/// Where a client's connection stands, for a join screen.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub enum ConnectionStatus {
    /// Not a networked client.
    #[default]
    Idle,
    Connecting,
    Connected,
    /// The connection could not be made, or ended.
    Failed(JoinFailure),
}

/// Why a client is not connected. [`JoinFailure::message`] says it plainly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JoinFailure {
    /// No answer from the host. A wrong or old code (a host makes a new
    /// secret each time it starts) looks the same as an unreachable host:
    /// netcode drops what it cannot decrypt without a word.
    NoAnswer,
    /// The host's clock says the attempt is too old.
    Expired,
    /// The host has no room.
    Full,
    /// The host ended the connection.
    ClosedByHost,
    /// The connection went quiet.
    Lost,
    /// This client left.
    Left,
    /// Could not start: no network, or no game hosted here to join.
    Setup(String),
}

impl JoinFailure {
    pub fn message(&self) -> String {
        match self {
            JoinFailure::NoAnswer => "The host did not answer. Check you have their latest code \
                (it changes each time they start a game), that their game is still open, and \
                that it is open to friends."
                .into(),
            JoinFailure::Expired => {
                "The host turned the connection down as too old. Check the date and time on both \
                 computers, then try again."
                    .into()
            }
            JoinFailure::Full => "The game is full.".into(),
            JoinFailure::ClosedByHost => "The host closed the connection.".into(),
            JoinFailure::Lost => "Lost the connection to the host.".into(),
            JoinFailure::Left => "You left the game.".into(),
            JoinFailure::Setup(why) => why.clone(),
        }
    }
}

/// Adds replicon, the renet transport, and players. Must come before any
/// plugin that registers replicated components or messages.
pub struct NetPlugin {
    pub mode: NetMode,
}

impl Default for NetPlugin {
    fn default() -> Self {
        Self {
            mode: NetMode::Offline,
        }
    }
}

impl Plugin for NetPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<StatesPlugin>() {
            app.add_plugins(StatesPlugin);
        }
        app.add_plugins((
            // Replicate every frame rather than on `FixedUpdate`, so building
            // still replicates while the simulation is paused.
            RepliconPlugins.set(ServerPlugin::new(PostUpdate)),
            RepliconRenetPlugins,
        ))
        .insert_resource(self.mode.role())
        .insert_resource(NetSettings {
            mode: self.mode.clone(),
        })
        .init_resource::<LocalNetId>()
        .init_resource::<LocalPlayer>()
        .init_resource::<ConnectionStatus>()
        .init_resource::<HostOptions>()
        .init_resource::<HostReachability>()
        .add_message::<HostRequest>()
        .replicate::<Player>()
        .add_server_message::<CommandRejected>(Channel::Unordered)
        .add_observer(assign_player)
        .add_message::<ClientConnection>()
        .add_systems(Startup, start_transport)
        .add_systems(PreUpdate, change_connection.before(ClientSystems::Receive))
        // Host-side bookkeeping, not simulation: kept out of `Update` and the
        // tick, so it can never be unordered against the command steps.
        .add_systems(
            Last,
            (
                hosting::handle_requests,
                hosting::poll_portmap,
                hosting::publish,
            )
                .chain()
                .run_if(is_server),
        )
        .add_systems(
            PreUpdate,
            (find_local_player, track_connection)
                .after(ClientSystems::Receive)
                .run_if(is_client),
        );
    }
}

/// Starts or ends a client app's connection after startup: for a game
/// client that opens on a menu, with [`NetMode::TestClient`] (a client with
/// no transport), and connects once the player has chosen a game. Failures
/// show in [`ConnectionStatus`]; nothing exits.
#[derive(Message, Clone, Debug)]
pub enum ClientConnection {
    /// Connect with [`NetMode::Join`] or [`NetMode::Connect`].
    Start(NetMode),
    /// Drop the connection, if any, and go back to [`ConnectionStatus::Idle`].
    End,
}

fn change_connection(
    mut commands: Commands,
    mut requests: MessageReader<ClientConnection>,
    mut settings: ResMut<NetSettings>,
    options: Res<HostOptions>,
    channels: Res<RepliconChannels>,
    mut status: ResMut<ConnectionStatus>,
) {
    for request in requests.read() {
        match request {
            ClientConnection::Start(mode) => {
                if mode.role() != Role::Client {
                    warn!("a client app cannot start {mode:?}");
                    continue;
                }
                settings.mode = mode.clone();
                begin(&mut commands, mode, &options, &channels, None);
            }
            ClientConnection::End => {
                commands.remove_resource::<NetcodeClientTransport>();
                commands.remove_resource::<RenetClient>();
                commands.remove_resource::<HostLink>();
                *status = ConnectionStatus::Idle;
            }
        }
    }
}

fn start_transport(
    mut commands: Commands,
    settings: Res<NetSettings>,
    options: Res<HostOptions>,
    channels: Res<RepliconChannels>,
    mut exit: MessageWriter<AppExit>,
) {
    begin(&mut commands, &settings.mode, &options, &channels, Some(&mut exit));
}

/// Sets up the transport for `mode`. With `exit`, a failure ends the app,
/// as at startup; without, it only shows in [`ConnectionStatus`].
fn begin(
    commands: &mut Commands,
    mode: &NetMode,
    options: &HostOptions,
    channels: &RepliconChannels,
    exit: Option<&mut MessageWriter<AppExit>>,
) {
    let failed = std::cell::Cell::new(false);
    let fail = || failed.set(true);
    let connection = || ConnectionConfig {
        server_channels_config: channels.server_configs(),
        client_channels_config: channels.client_configs(),
        ..Default::default()
    };
    let connect = |commands: &mut Commands, addr: SocketAddr, secret: SessionSecret| {
        let client_id = new_client_id();
        match join_transport(addr, secret, client_id) {
            Ok(transport) => {
                info!("connecting to {addr} as client {client_id}");
                commands.insert_resource(LocalNetId(client_id));
                commands.insert_resource(RenetClient::new(connection()));
                commands.insert_resource(transport);
                commands.insert_resource(ConnectionStatus::Connecting);
            }
            Err(err) => {
                error!("cannot connect to {addr}: {err}");
                commands.insert_resource(ConnectionStatus::Failed(JoinFailure::Setup(format!(
                    "Could not start connecting: {err}"
                ))));
                fail();
            }
        }
    };
    match mode {
        NetMode::Host { port } => {
            let secret = options.secret.unwrap_or_else(SessionSecret::random);
            match host_transport(*port, &secret) {
                Ok((transport, listen)) => {
                    info!("hosting on UDP port {}", listen.port());
                    commands.insert_resource(ListenAddr(SocketAddr::new(
                        Ipv4Addr::LOCALHOST.into(),
                        listen.port(),
                    )));
                    commands.insert_resource(RenetServer::new(connection()));
                    commands.insert_resource(transport);
                    hosting::start_session(commands, listen.port(), secret, options.open);
                }
                Err(err) => {
                    error!("cannot host on UDP port {port}: {err}");
                    fail();
                }
            }
        }
        NetMode::Join { addr } => {
            let local = (addr.ip().is_loopback() || addr.ip().is_unspecified())
                .then(|| local_host(addr.port()))
                .flatten();
            match local {
                Some(link) => {
                    let secret = link.secret();
                    // The host's own client can see and change its hosting.
                    commands.insert_resource(link);
                    connect(commands, *addr, secret);
                }
                None => {
                    let why = format!(
                        "No game is hosted in this process at {addr}. To join another \
                         computer's game, use its join code."
                    );
                    error!("{why}");
                    commands.insert_resource(ConnectionStatus::Failed(JoinFailure::Setup(why)));
                    fail();
                }
            }
        }
        NetMode::Connect(code) => match code.route {
            HostRoute::Udp(addr) => connect(commands, addr, code.secret),
        },
        NetMode::Offline | NetMode::TestClient => {}
    }
    if failed.get()
        && let Some(exit) = exit
    {
        exit.write(AppExit::error());
    }
}

/// Binds the server socket. Returns the transport and the bound address.
fn host_transport(
    port: u16,
    secret: &SessionSecret,
) -> Result<(NetcodeServerTransport, SocketAddr), Box<dyn std::error::Error>> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port))?;
    let listen = socket.local_addr()?;
    let config = ServerConfig {
        current_time: SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?,
        max_clients: MAX_PLAYERS,
        protocol_id: PROTOCOL_ID,
        public_addresses: vec![SESSION_HOST],
        authentication: ServerAuthentication::Secure {
            private_key: secret.netcode_key(),
        },
    };
    Ok((NetcodeServerTransport::new(config, socket)?, listen))
}

/// A connect token for `addr`, made by the client from the session secret.
fn connect_token(
    addr: SocketAddr,
    secret: &SessionSecret,
    client_id: u64,
) -> Result<ConnectToken, Box<dyn std::error::Error>> {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?;
    let mut token = ConnectToken::generate(
        now,
        PROTOCOL_ID,
        TOKEN_EXPIRE_SECS,
        client_id,
        TIMEOUT_SECS,
        // The encrypted host list the server checks: see `SESSION_HOST`.
        vec![SESSION_HOST],
        None,
        &secret.netcode_key(),
    )?;
    // The public list the client dials.
    token.server_addresses = [None; 32];
    token.server_addresses[0] = Some(addr);
    Ok(token)
}

fn join_transport(
    addr: SocketAddr,
    secret: SessionSecret,
    client_id: u64,
) -> Result<NetcodeClientTransport, Box<dyn std::error::Error>> {
    let bind: SocketAddr = match addr {
        SocketAddr::V4(_) => (Ipv4Addr::UNSPECIFIED, 0).into(),
        SocketAddr::V6(_) => (Ipv6Addr::UNSPECIFIED, 0).into(),
    };
    let socket = UdpSocket::bind(bind)?;
    let authentication = ClientAuthentication::Secure {
        connect_token: connect_token(addr, &secret, client_id)?,
    };
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?;
    Ok(NetcodeClientTransport::new(now, authentication, socket)?)
}

/// A random client id. Netcode refuses a second connection with the same
/// one, so it must not repeat.
fn new_client_id() -> u64 {
    u64::from_le_bytes(generate_random_bytes::<8>())
}

/// Follows the client transport into [`ConnectionStatus`], and logs why a
/// connection ended.
fn track_connection(
    transport: Option<Res<NetcodeClientTransport>>,
    client: Option<Res<RenetClient>>,
    mut status: ResMut<ConnectionStatus>,
) {
    let (Some(transport), Some(client)) = (transport, client) else {
        return;
    };
    let next = if let Some(reason) = transport.disconnect_reason() {
        ConnectionStatus::Failed(match reason {
            NetcodeDisconnectReason::ConnectTokenExpired => JoinFailure::Expired,
            NetcodeDisconnectReason::ConnectionRequestTimedOut
            | NetcodeDisconnectReason::ConnectionResponseTimedOut => JoinFailure::NoAnswer,
            NetcodeDisconnectReason::ConnectionDenied => JoinFailure::Full,
            NetcodeDisconnectReason::DisconnectedByServer => JoinFailure::ClosedByHost,
            NetcodeDisconnectReason::ConnectionTimedOut => JoinFailure::Lost,
            NetcodeDisconnectReason::DisconnectedByClient => JoinFailure::Left,
        })
    } else if client.is_connected() {
        ConnectionStatus::Connected
    } else if client.is_disconnected() {
        ConnectionStatus::Failed(JoinFailure::Lost)
    } else {
        ConnectionStatus::Connecting
    };
    if *status != next {
        match &next {
            ConnectionStatus::Failed(failure) => error!("not connected: {}", failure.message()),
            ConnectionStatus::Connected => info!("connected to the host"),
            _ => {}
        }
        *status = next;
    }
}

/// Gives each authorized client a player number and colour, and replicates
/// it to everyone. Runs on the server.
fn assign_player(
    add: On<Add<AuthorizedClient>>,
    mut commands: Commands,
    players: Query<&Player>,
    network_ids: Query<&NetworkId>,
) {
    let used: Vec<PlayerId> = players.iter().map(|player| player.id).collect();
    let Some(id) = (1..=MAX_PLAYERS as u8)
        .map(PlayerId)
        .find(|id| !used.contains(id))
    else {
        warn!("refusing client `{}`: the game is full", add.entity);
        commands.write_message(DisconnectRequest { client: add.entity });
        return;
    };
    let net_id = network_ids
        .get(add.entity)
        .map(|id| id.get())
        .unwrap_or_default();
    info!("player {} joined (client {net_id})", id.0);
    commands.entity(add.entity).insert((
        Player {
            id,
            color: id.color(),
            net_id,
        },
        Replicated,
    ));
}

fn find_local_player(
    net_id: Res<LocalNetId>,
    players: Query<(Entity, &Player)>,
    mut local: ResMut<LocalPlayer>,
) {
    let found = players
        .iter()
        .find(|(_, player)| player.net_id == net_id.0)
        .map(|(entity, player)| LocalPlayer {
            entity: Some(entity),
            id: Some(player.id),
        })
        .unwrap_or_default();
    if local.entity != found.entity {
        *local = found;
    }
}

/// Sends a rejection to the client that issued a command.
pub fn reject(
    writer: &mut MessageWriter<ToClients<CommandRejected>>,
    client: ClientId,
    reason: impl Into<String>,
) {
    writer.write(ToClients {
        targets: SendTargets::Single(client),
        message: CommandRejected {
            reason: reason.into(),
        },
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_tokens_dial_the_host_but_name_the_session() {
        let addr: SocketAddr = "192.168.1.20:7777".parse().unwrap();
        let token = connect_token(addr, &SessionSecret::random(), 42).unwrap();
        assert_eq!(token.server_addresses[0], Some(addr));
        assert!(token.server_addresses[1..].iter().all(Option::is_none));
        assert_eq!(token.protocol_id, PROTOCOL_ID);
        assert_eq!(token.client_id, 42);
    }

    #[test]
    fn client_ids_do_not_repeat() {
        assert_ne!(new_client_id(), new_client_id());
    }
}
