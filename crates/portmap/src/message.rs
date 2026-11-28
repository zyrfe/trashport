//! What to tell a player about an [`Outcome`]: one sentence on what
//! happened, one on what they can do. No jargon beyond "router" and "port",
//! except naming the router setting they would have to look for.

use crate::{AddressKind, Outcome, Refusal};

impl Outcome {
    /// What happened, in one plain sentence.
    pub fn summary(&self) -> String {
        match self {
            Outcome::Mapped(mapping) => format!(
                "Your router opened port {}, so friends can join you over the internet.",
                mapping.external_port
            ),
            Outcome::NotReachable { kind, .. } => match kind {
                AddressKind::CarrierNat => "Your router opened the port, but your internet provider \
                    puts another router in front of it, so friends still can't reach you."
                    .into(),
                AddressKind::Private => "Your router opened the port, but there is another router \
                    between it and the internet, so friends still can't reach you."
                    .into(),
                AddressKind::Public | AddressKind::Unknown => "Your router opened the port, but it \
                    did not say what your internet address is, so there is no code that would \
                    work for friends."
                    .into(),
            },
            Outcome::NoGateway { .. } => "Your router did not answer a request to open a port. \
                It may not support it, or the setting may be turned off."
                .into(),
            Outcome::Refused { port, reason } => match reason {
                Refusal::NotAuthorized => format!("Your router refused to open port {port}."),
                Refusal::PortsTaken { first, last } if first == last => format!(
                    "Your router has already given port {first} to another device."
                ),
                Refusal::PortsTaken { first, last } => format!(
                    "Your router has already given ports {first} to {last} to other devices."
                ),
                Refusal::NoResources => format!(
                    "Your router could not open port {port} right now: it is out of room, or not \
                     connected to the internet."
                ),
                Refusal::Other(_) => format!("Your router would not open port {port}."),
            },
            Outcome::TimedOut { .. } => {
                "Your router started to answer, then stopped before the port was open.".into()
            }
        }
    }

    /// What the player can do next, in one or two plain sentences.
    pub fn next_step(&self) -> String {
        match self {
            Outcome::Mapped(_) => "Send your friends the join code.".into(),
            Outcome::NotReachable { kind, mapping } => match kind {
                AddressKind::CarrierNat => "Use a hosted server or a private network tool \
                    instead. Some internet providers will give you your own address if you ask."
                    .into(),
                AddressKind::Private => format!(
                    "If you have two routers at home, open UDP port {} on the outer one as well. \
                     Otherwise use a hosted server or a private network tool instead.",
                    mapping.external_port
                ),
                AddressKind::Public | AddressKind::Unknown => "Use a hosted server or a private \
                    network tool instead."
                    .into(),
            },
            Outcome::NoGateway { port } => format!(
                "Turn on the router's automatic port setting (often called UPnP or NAT-PMP), or \
                 open UDP port {port} to this computer in the router's settings."
            ),
            Outcome::Refused { port, reason } => match reason {
                Refusal::PortsTaken { .. } => format!(
                    "Close the other game or device using that port, or host on another port. \
                     You can also open UDP port {port} to this computer in the router's settings."
                ),
                Refusal::NoResources => "Check the router is online, then try again.".into(),
                Refusal::NotAuthorized | Refusal::Other(_) => format!(
                    "Turn on the router's automatic port setting (often called UPnP or NAT-PMP), \
                     or open UDP port {port} to this computer in the router's settings."
                ),
            },
            Outcome::TimedOut { port } => format!(
                "Try again. If it keeps happening, restart the router or open UDP port {port} to \
                 this computer in its settings."
            ),
        }
    }

    /// The summary and the next step together.
    pub fn message(&self) -> String {
        format!("{} {}", self.summary(), self.next_step())
    }

    /// A short technical line for logs and bug reports.
    pub fn detail(&self) -> String {
        match self {
            Outcome::Mapped(m) | Outcome::NotReachable { mapping: m, .. } => format!(
                "{} via {} at {}, outside port {} ({:?} address), lease {:?}",
                if matches!(self, Outcome::Mapped(_)) {
                    "mapped"
                } else {
                    "mapped but not reachable"
                },
                m.method,
                crate::masked(m.gateway),
                m.external_port,
                m.kind(),
                m.lease
            ),
            Outcome::NoGateway { port } => format!("no gateway answered for port {port}"),
            Outcome::Refused { port, reason } => format!("port {port} refused: {reason}"),
            Outcome::TimedOut { port } => format!("gateway timed out mapping port {port}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
    use std::time::{Duration, Instant};

    use super::*;
    use crate::{Handle, Lease, MapRequest, Mapping, Method};

    fn mapping(ip: &str) -> Mapping {
        Mapping {
            method: Method::NatPmp,
            gateway: IpAddr::V4(Ipv4Addr::new(192, 168, 1, 1)),
            local: SocketAddrV4::new(Ipv4Addr::new(192, 168, 1, 20), 7777),
            external_ip: Some(ip.parse().unwrap()),
            external_port: 7777,
            lease: Lease::Finite(Duration::from_secs(3600)),
            granted: Instant::now(),
            request: MapRequest::udp(7777),
            handle: Handle::NatPmp(SocketAddr::from(([192, 168, 1, 1], 5351))),
        }
    }

    const JARGON: [&str; 6] = ["NAT ", "CGNAT", "IGD", "SOAP", "SSDP", "RFC"];

    fn all() -> Vec<Outcome> {
        vec![
            Outcome::from_mapping(mapping("81.2.69.160")),
            Outcome::from_mapping(mapping("100.72.0.9")),
            Outcome::from_mapping(mapping("10.0.0.5")),
            Outcome::NotReachable {
                mapping: mapping("0.0.0.0"),
                kind: AddressKind::Unknown,
            },
            Outcome::NoGateway { port: 7777 },
            Outcome::Refused {
                port: 7777,
                reason: Refusal::NotAuthorized,
            },
            Outcome::Refused {
                port: 7777,
                reason: Refusal::PortsTaken {
                    first: 7777,
                    last: 7784,
                },
            },
            Outcome::Refused {
                port: 7777,
                reason: Refusal::NoResources,
            },
            Outcome::Refused {
                port: 7777,
                reason: Refusal::Other("UPnP error 501".into()),
            },
            Outcome::TimedOut { port: 7777 },
        ]
    }

    #[test]
    fn mappings_are_sorted_by_their_outside_address() {
        assert!(matches!(Outcome::from_mapping(mapping("81.2.69.160")), Outcome::Mapped(_)));
        assert!(matches!(
            Outcome::from_mapping(mapping("100.72.0.9")),
            Outcome::NotReachable {
                kind: AddressKind::CarrierNat,
                ..
            }
        ));
        assert!(matches!(
            Outcome::from_mapping(mapping("192.168.0.2")),
            Outcome::NotReachable {
                kind: AddressKind::Private,
                ..
            }
        ));
        let reachable = Outcome::from_mapping(mapping("81.2.69.160"));
        assert_eq!(
            reachable.reachable_at(),
            Some("81.2.69.160:7777".parse().unwrap())
        );
        assert_eq!(Outcome::from_mapping(mapping("10.0.0.5")).reachable_at(), None);
    }

    #[test]
    fn every_outcome_says_what_happened_and_what_to_do() {
        for outcome in all() {
            let (summary, next) = (outcome.summary(), outcome.next_step());
            assert!(summary.ends_with('.') && next.ends_with('.'), "{outcome:?}");
            assert!(summary.len() < 200 && next.len() < 260, "{summary} {next}");
            for word in JARGON {
                assert!(!summary.contains(word) && !next.contains(word), "{word}: {summary} {next}");
            }
            assert!(!summary.contains("  ") && !next.contains("  "), "{summary} {next}");
            assert!(!outcome.detail().is_empty());
        }
    }

    #[test]
    fn double_nat_and_carrier_nat_are_told_apart() {
        let carrier = Outcome::from_mapping(mapping("100.72.0.9"));
        assert!(carrier.summary().contains("internet provider"));
        assert!(carrier.next_step().contains("hosted server"));
        let double = Outcome::from_mapping(mapping("10.0.0.5"));
        assert!(double.summary().contains("another router"));
        assert!(double.next_step().contains("outer one"));
        assert!(double.message().starts_with(&double.summary()));
    }

    #[test]
    fn failures_name_the_port_to_open_by_hand() {
        for outcome in [
            Outcome::NoGateway { port: 7777 },
            Outcome::TimedOut { port: 7777 },
            Outcome::Refused {
                port: 7777,
                reason: Refusal::NotAuthorized,
            },
        ] {
            assert!(outcome.next_step().contains("UDP port 7777"), "{outcome:?}");
            assert!(outcome.mapping().is_none());
        }
    }
}
