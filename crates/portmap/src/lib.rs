//! Automatic port mapping for a host: ask the home router to forward a UDP
//! port to this machine, and say honestly whether that makes the host
//! reachable from the internet.
//!
//! Three ways to ask, tried in order, using whichever works first:
//!
//! - UPnP IGD (`WANIPConnection:1`, `:2` and `WANPPPConnection:1`), through
//!   `igd-next`'s blocking client.
//! - NAT-PMP (RFC 6886), written here: [`natpmp`].
//! - PCP (RFC 6887), NAT-PMP's successor on the same port: [`pcp`].
//!
//! Every call blocks, with a timeout on every network step, and is meant for
//! a worker thread; [`Keeper`] is that thread, renewing the lease and
//! removing the mapping when stopped. There is no async runtime and no
//! dependency on the game.
//!
//! A mapping succeeding does not by itself make a host reachable: the
//! router's own outside address may be private (a second router in front of
//! it) or carrier-grade NAT (the provider's). [`map`] classifies the
//! address the gateway reports ([`classify`]) and says so in its
//! [`Outcome`]. Nothing here contacts anything but the local gateway.

pub mod address;
pub mod fake;
mod keeper;
mod message;
pub mod natpmp;
pub mod pcp;
pub mod schedule;
mod udp;
mod upnp;

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

pub use address::{AddressKind, classify, masked};
pub use keeper::{Event, Keeper};

/// The lease asked for when none is given: an hour, renewed at half-life.
pub const DEFAULT_LEASE: Duration = Duration::from_secs(3600);

/// How a mapping was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Method {
    /// UPnP Internet Gateway Device; `igd` is the service version, 1 or 2.
    Upnp { igd: u8 },
    NatPmp,
    Pcp,
}

impl fmt::Display for Method {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Method::Upnp { igd } => write!(f, "UPnP IGD v{igd}"),
            Method::NatPmp => f.write_str("NAT-PMP"),
            Method::Pcp => f.write_str("PCP"),
        }
    }
}

/// How long a mapping lasts unless renewed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lease {
    Finite(Duration),
    /// The router refused finite leases. It lasts until removed or the
    /// router restarts, so it is removed on shutdown.
    Permanent,
}

/// What to map: UDP `external_port` on the router to `local_port` here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapRequest {
    /// The port this machine listens on.
    pub local_port: u16,
    /// The outside port to ask for first; 0 means the same as `local_port`.
    /// If it is taken the next ports up are tried.
    pub external_port: u16,
    /// The lease to ask for. Routers may grant less.
    pub lease: Duration,
    /// Shown in the router's mapping list.
    pub description: String,
}

impl MapRequest {
    /// The same port outside as inside, the default lease.
    pub fn udp(local_port: u16) -> Self {
        Self {
            local_port,
            external_port: 0,
            lease: DEFAULT_LEASE,
            description: "Trashport".into(),
        }
    }

    fn preferred_external(&self) -> u16 {
        if self.external_port == 0 {
            self.local_port
        } else {
            self.external_port
        }
    }

    fn lease_secs(&self) -> u32 {
        self.lease.as_secs().clamp(1, u32::MAX as u64) as u32
    }
}

/// Which ways to try, and how long to wait.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub upnp: bool,
    pub natpmp: bool,
    pub pcp: bool,
    /// Where NAT-PMP and PCP requests go. The default gateway on port 5351
    /// when `None`; tests point it at a [`fake::FakeGateway`].
    pub gateway: Option<SocketAddr>,
    /// How long to wait for a UPnP gateway to answer discovery.
    pub search_timeout: Duration,
    /// How long one NAT-PMP or PCP request waits, retries included.
    pub request_timeout: Duration,
    /// How many outside ports to try, counting up, when one is taken.
    pub port_attempts: u16,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            upnp: true,
            natpmp: true,
            pcp: true,
            gateway: None,
            search_timeout: Duration::from_secs(3),
            request_timeout: Duration::from_secs(3),
            port_attempts: 8,
        }
    }
}

impl Config {
    /// Only NAT-PMP, at `gateway`: for tests against a [`fake::FakeGateway`].
    pub fn natpmp_only(gateway: SocketAddr) -> Self {
        Self {
            upnp: false,
            natpmp: true,
            pcp: false,
            gateway: Some(gateway),
            search_timeout: Duration::from_millis(500),
            request_timeout: Duration::from_millis(800),
            port_attempts: 8,
        }
    }
}

/// A port the router has opened.
#[derive(Clone, Debug)]
pub struct Mapping {
    pub method: Method,
    /// The router that holds the mapping.
    pub gateway: IpAddr,
    /// Where the router forwards to: this machine's address toward it.
    pub local: SocketAddrV4,
    /// The router's own outside address, if it said.
    pub external_ip: Option<IpAddr>,
    /// The outside port, which may differ from the one asked for.
    pub external_port: u16,
    pub lease: Lease,
    /// When the router granted (or last renewed) the lease.
    pub granted: Instant,
    request: MapRequest,
    handle: Handle,
}

#[derive(Clone, Debug)]
enum Handle {
    Upnp(Box<igd_next::Gateway>),
    NatPmp(SocketAddr),
    Pcp { gateway: SocketAddr, nonce: [u8; 12] },
}

impl Mapping {
    /// The outside address and port friends would use, if the router said
    /// what its outside address is.
    pub fn external(&self) -> Option<SocketAddr> {
        self.external_ip
            .map(|ip| SocketAddr::new(ip, self.external_port))
    }

    /// What the outside address says about reachability.
    pub fn kind(&self) -> AddressKind {
        self.external_ip.map(classify).unwrap_or(AddressKind::Unknown)
    }

    /// How long the lease has left, `None` for a permanent one.
    pub fn remaining(&self) -> Option<Duration> {
        match self.lease {
            Lease::Finite(lease) => Some(lease.saturating_sub(self.granted.elapsed())),
            Lease::Permanent => None,
        }
    }

    /// What was asked for, to map again after a loss.
    pub fn request(&self) -> &MapRequest {
        &self.request
    }

    /// Whether friends would see a different address or port than `other`.
    pub fn same_place_as(&self, other: &Mapping) -> bool {
        self.external_ip == other.external_ip && self.external_port == other.external_port
    }
}

/// Why the router would not open the port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The router has automatic port opening turned off, or refuses this
    /// machine.
    NotAuthorized,
    /// Every outside port tried was already given to another device.
    PortsTaken { first: u16, last: u16 },
    /// The router is out of mappings, or has no outside address right now.
    NoResources,
    /// Anything else, with the router's own words.
    Other(String),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::NotAuthorized => f.write_str("not authorized"),
            Refusal::PortsTaken { first, last } if first == last => {
                write!(f, "port {first} is taken")
            }
            Refusal::PortsTaken { first, last } => write!(f, "ports {first}-{last} are taken"),
            Refusal::NoResources => f.write_str("out of resources"),
            Refusal::Other(detail) => f.write_str(detail),
        }
    }
}

/// Why asking failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Nothing answered: no UPnP, NAT-PMP or PCP on this network.
    NoGateway,
    /// A gateway was found but stopped answering.
    TimedOut,
    /// The gateway answered no.
    Refused(Refusal),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::NoGateway => f.write_str("no gateway answered"),
            Failure::TimedOut => f.write_str("the gateway stopped answering"),
            Failure::Refused(refusal) => write!(f, "refused: {refusal}"),
        }
    }
}

/// The result of asking for a mapping. See [`Outcome::summary`] and
/// [`Outcome::next_step`] for what to tell a player.
#[derive(Clone, Debug)]
pub enum Outcome {
    /// The port is open at a public address: friends can reach the host.
    Mapped(Mapping),
    /// The router opened the port, but its own outside address is not a
    /// public one (`kind` is private, carrier-grade NAT, or unknown), so
    /// the internet still cannot reach the host.
    NotReachable { mapping: Mapping, kind: AddressKind },
    /// No UPnP, NAT-PMP or PCP answered.
    NoGateway { port: u16 },
    /// The router said no.
    Refused { port: u16, reason: Refusal },
    /// A router was found but stopped answering.
    TimedOut { port: u16 },
}

impl Outcome {
    /// Sorts a mapping by its outside address.
    pub fn from_mapping(mapping: Mapping) -> Self {
        match mapping.kind() {
            AddressKind::Public => Outcome::Mapped(mapping),
            kind => Outcome::NotReachable { mapping, kind },
        }
    }

    /// The outcome of a failure to map `port`.
    pub fn failed(port: u16, failure: Failure) -> Self {
        match failure {
            Failure::NoGateway => Outcome::NoGateway { port },
            Failure::TimedOut => Outcome::TimedOut { port },
            Failure::Refused(reason) => Outcome::Refused { port, reason },
        }
    }

    /// The mapping, reachable or not, that has to be removed later.
    pub fn mapping(&self) -> Option<&Mapping> {
        match self {
            Outcome::Mapped(mapping) | Outcome::NotReachable { mapping, .. } => Some(mapping),
            _ => None,
        }
    }

    /// Where friends on the internet can reach the host, only when they can.
    pub fn reachable_at(&self) -> Option<SocketAddr> {
        match self {
            Outcome::Mapped(mapping) => mapping.external(),
            _ => None,
        }
    }
}

/// Asks the router to map a UDP port, trying UPnP, then NAT-PMP, then PCP.
/// Blocks for up to a few seconds per method.
pub fn map(request: &MapRequest, config: &Config) -> Outcome {
    let port = request.local_port;
    let mut failures = Vec::new();
    let mut ssdp_gateway = None;
    if config.upnp {
        match upnp::map(request, config) {
            Ok(mapping) => return Outcome::from_mapping(mapping),
            Err((failure, gateway)) => {
                failures.push(failure);
                ssdp_gateway = gateway;
            }
        }
    }
    if config.natpmp || config.pcp {
        let gateway = config.gateway.or_else(|| {
            default_gateway()
                .or(ssdp_gateway)
                .map(|ip| SocketAddr::new(ip.into(), natpmp::PORT))
        });
        match gateway {
            Some(gateway) => {
                let mut try_pcp = config.pcp;
                if config.natpmp {
                    match udp::natpmp_map(gateway, request, config) {
                        Ok(mapping) => return Outcome::from_mapping(mapping),
                        Err(udp::PmpError::PcpOnly) => {}
                        Err(udp::PmpError::Failed(failure)) => {
                            // Silence on 5351 means PCP will be silent too.
                            try_pcp &= failure != Failure::NoGateway;
                            failures.push(failure);
                        }
                    }
                }
                if try_pcp {
                    match udp::pcp_map(gateway, request, config, None) {
                        Ok(mapping) => return Outcome::from_mapping(mapping),
                        Err(failure) => failures.push(failure),
                    }
                }
            }
            None => failures.push(Failure::NoGateway),
        }
    }
    Outcome::failed(port, worst(failures))
}

/// The most useful failure to report: a refusal says the most, a timeout
/// says a router was there, silence says least.
fn worst(failures: Vec<Failure>) -> Failure {
    let mut best = Failure::NoGateway;
    for failure in failures {
        best = match (&best, failure) {
            (Failure::Refused(_), _) => best,
            (_, refused @ Failure::Refused(_)) => refused,
            (_, Failure::TimedOut) => Failure::TimedOut,
            (_, Failure::NoGateway) => best,
        };
    }
    best
}

/// The outside address as NAT-PMP or PCP on the same router reports it.
/// miniupnpd answers UPnP's question with an empty address when its own
/// outside address is private (a router behind another router), and
/// NAT-PMP still says what it is, which is what tells double NAT apart from
/// not knowing. A question, not a mapping: nothing is opened.
pub(crate) fn outside_from_natpmp(gateway: Ipv4Addr, config: &Config) -> Option<IpAddr> {
    if !config.natpmp && !config.pcp {
        return None;
    }
    let target = config
        .gateway
        .unwrap_or_else(|| SocketAddr::new(gateway.into(), natpmp::PORT));
    udp::natpmp_external(target, config)
        .ok()
        .filter(|ip| !ip.is_unspecified())
}

/// Renews a mapping before its lease runs out, also re-reading the outside
/// address. The returned mapping may have a different outside port or
/// address than before; compare with [`Mapping::same_place_as`].
pub fn renew(mapping: &Mapping, config: &Config) -> Result<Mapping, Failure> {
    match &mapping.handle {
        Handle::Upnp(gateway) => upnp::renew(gateway, mapping),
        Handle::NatPmp(gateway) => {
            let mut request = mapping.request.clone();
            request.external_port = mapping.external_port;
            udp::natpmp_map(*gateway, &request, config).map_err(|err| match err {
                udp::PmpError::PcpOnly => Failure::Refused(Refusal::Other(
                    "the router stopped speaking NAT-PMP".into(),
                )),
                udp::PmpError::Failed(failure) => failure,
            })
        }
        Handle::Pcp { gateway, nonce } => {
            let mut request = mapping.request.clone();
            request.external_port = mapping.external_port;
            udp::pcp_map(*gateway, &request, config, Some(*nonce))
        }
    }
}

/// Removes a mapping.
pub fn unmap(mapping: &Mapping, config: &Config) -> Result<(), Failure> {
    match &mapping.handle {
        Handle::Upnp(gateway) => upnp::remove(gateway, mapping.external_port),
        Handle::NatPmp(gateway) => udp::natpmp_unmap(*gateway, mapping.request.local_port, config),
        Handle::Pcp { gateway, nonce } => udp::pcp_unmap(*gateway, mapping, *nonce, config),
    }
}

/// An entry in a UPnP router's own mapping list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub external_port: u16,
    pub internal_client: String,
    pub internal_port: u16,
    pub lease_secs: u32,
    pub description: String,
    pub enabled: bool,
}

/// Looks the mapping up in the router's mapping list. `Ok(None)` when it is
/// not listed; `Err` when the router cannot list (NAT-PMP and PCP have no
/// list at all).
pub fn find_listing(mapping: &Mapping) -> Result<Option<Listed>, String> {
    match &mapping.handle {
        Handle::Upnp(gateway) => upnp::find(gateway, mapping.external_port),
        Handle::NatPmp(_) | Handle::Pcp { .. } => {
            Err(format!("{} has no mapping list to check", mapping.method))
        }
    }
}

/// What a probe of the network found, without mapping anything.
#[derive(Clone, Debug)]
pub struct Survey {
    /// This machine's address on the local network.
    pub local: Option<Ipv4Addr>,
    /// The default gateway, from the operating system's routing table.
    pub default_gateway: Option<Ipv4Addr>,
    /// UPnP: the gateway and its service, or why not.
    pub upnp: Result<UpnpFound, Failure>,
    /// NAT-PMP: the outside address, or why not.
    pub natpmp: Result<IpAddr, Failure>,
    /// PCP: whether a server answered.
    pub pcp: Result<(), Failure>,
}

/// A UPnP gateway found by [`survey`].
#[derive(Clone, Debug)]
pub struct UpnpFound {
    pub gateway: SocketAddr,
    pub service_type: String,
    pub external_ip: Result<IpAddr, String>,
}

/// Looks for each way of mapping and reports what answered. Maps nothing.
pub fn survey(config: &Config) -> Survey {
    let default_gateway = default_gateway();
    let upnp = if config.upnp {
        upnp::survey(config)
    } else {
        Err(Failure::NoGateway)
    };
    let ssdp_gateway = upnp.as_ref().ok().and_then(|found| match found.gateway.ip() {
        IpAddr::V4(ip) => Some(ip),
        IpAddr::V6(_) => None,
    });
    let gateway = config.gateway.or_else(|| {
        default_gateway
            .or(ssdp_gateway)
            .map(|ip| SocketAddr::new(ip.into(), natpmp::PORT))
    });
    let (natpmp, pcp) = match gateway {
        Some(gateway) => (
            if config.natpmp {
                udp::natpmp_external(gateway, config)
            } else {
                Err(Failure::NoGateway)
            },
            if config.pcp {
                udp::pcp_announce(gateway, config)
            } else {
                Err(Failure::NoGateway)
            },
        ),
        None => (Err(Failure::NoGateway), Err(Failure::NoGateway)),
    };
    Survey {
        local: lan_ipv4(),
        default_gateway,
        upnp,
        natpmp,
        pcp,
    }
}

/// The default gateway's IPv4 address, from the routing table.
pub fn default_gateway() -> Option<Ipv4Addr> {
    netdev::get_default_gateway()
        .ok()?
        .ipv4
        .into_iter()
        .find(|ip| !ip.is_unspecified())
}

/// This machine's IPv4 address on the route toward `target`. Connecting a
/// UDP socket only picks a route; it sends nothing.
pub fn local_ipv4_toward(target: Ipv4Addr) -> std::io::Result<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    socket.connect((target, 9))?;
    match socket.local_addr()? {
        SocketAddr::V4(addr) => Ok(*addr.ip()),
        SocketAddr::V6(_) => Err(std::io::Error::other("no IPv4 route")),
    }
}

/// This machine's address on its local network: the one the default route
/// would use. `None` without a network. Nothing is sent, and it is cheap
/// enough to call from a frame.
pub fn lan_ipv4() -> Option<Ipv4Addr> {
    // 192.0.2.1 is a documentation address: only used to pick a route.
    local_ipv4_toward(Ipv4Addr::new(192, 0, 2, 1))
        .ok()
        .filter(|ip| !ip.is_unspecified() && !ip.is_loopback())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refusals_outrank_timeouts_outrank_silence() {
        assert_eq!(worst(vec![]), Failure::NoGateway);
        assert_eq!(worst(vec![Failure::NoGateway, Failure::TimedOut]), Failure::TimedOut);
        assert_eq!(
            worst(vec![
                Failure::TimedOut,
                Failure::Refused(Refusal::NotAuthorized),
                Failure::NoGateway
            ]),
            Failure::Refused(Refusal::NotAuthorized)
        );
    }

    #[test]
    fn requests_default_to_the_same_port_outside() {
        let request = MapRequest::udp(7777);
        assert_eq!(request.preferred_external(), 7777);
        assert_eq!(request.lease_secs(), 3600);
        let request = MapRequest {
            external_port: 40000,
            lease: Duration::ZERO,
            ..MapRequest::udp(7777)
        };
        assert_eq!(request.preferred_external(), 40000);
        assert_eq!(request.lease_secs(), 1, "a lease of 0 would be permanent");
    }

    #[test]
    fn natpmp_fills_in_an_outside_address_upnp_left_blank() {
        let gateway = fake::FakeGateway::start(fake::Behaviour {
            external_ip: Ipv4Addr::new(192, 168, 7, 2),
            ..Default::default()
        })
        .unwrap();
        let config = Config::natpmp_only(gateway.addr());
        let ip = outside_from_natpmp(Ipv4Addr::LOCALHOST, &config).unwrap();
        assert_eq!(classify(ip), AddressKind::Private);
        assert!(gateway.mappings().is_empty(), "asking maps nothing");
        let off = Config {
            natpmp: false,
            pcp: false,
            ..config
        };
        assert_eq!(outside_from_natpmp(Ipv4Addr::LOCALHOST, &off), None);
    }

    #[test]
    fn loopback_route_is_loopback() {
        assert_eq!(
            local_ipv4_toward(Ipv4Addr::LOCALHOST).unwrap(),
            Ipv4Addr::LOCALHOST
        );
    }
}
