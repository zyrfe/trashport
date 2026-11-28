//! What kind of address a gateway reports as its outside address.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// What a gateway's external address says about whether the internet can
/// reach it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AddressKind {
    /// A public internet address: a mapping there makes the host reachable.
    Public,
    /// A private address (10/8, 172.16/12, 192.168/16, or IPv6 fc00::/7):
    /// another router sits between this one and the internet (double NAT).
    Private,
    /// Carrier-grade NAT (100.64.0.0/10, or DS-Lite's 192.0.0.0/29): the
    /// internet provider shares one public address among many customers.
    CarrierNat,
    /// Missing, unspecified, loopback, link-local, multicast, documentation
    /// or reserved: nothing to give friends.
    Unknown,
}

impl AddressKind {
    /// A mapping at an address of this kind can be reached from the internet.
    pub fn is_public(self) -> bool {
        self == AddressKind::Public
    }
}

/// Classifies an address a gateway reported as its external one.
pub fn classify(ip: IpAddr) -> AddressKind {
    match ip {
        IpAddr::V4(ip) => classify_v4(ip),
        IpAddr::V6(ip) => match ip.to_ipv4_mapped() {
            Some(v4) => classify_v4(v4),
            None => classify_v6(ip),
        },
    }
}

fn classify_v4(ip: Ipv4Addr) -> AddressKind {
    let [a, b, c, _] = ip.octets();
    if ip.is_private() {
        return AddressKind::Private;
    }
    // 100.64.0.0/10, RFC 6598.
    if a == 100 && (b & 0xc0) == 64 {
        return AddressKind::CarrierNat;
    }
    // 192.0.0.0/29, DS-Lite (RFC 6333): the provider's NAT, by another name.
    if a == 192 && b == 0 && c == 0 && ip.octets()[3] < 8 {
        return AddressKind::CarrierNat;
    }
    let documentation = (a == 192 && b == 0 && c == 2)
        || (a == 198 && b == 51 && c == 100)
        || (a == 203 && b == 0 && c == 113);
    let benchmarking = a == 198 && (b & 0xfe) == 18;
    if a == 0
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_broadcast()
        || a >= 240
        || documentation
        || benchmarking
        || (a == 192 && b == 0 && c == 0)
    {
        return AddressKind::Unknown;
    }
    AddressKind::Public
}

fn classify_v6(ip: Ipv6Addr) -> AddressKind {
    let first = ip.segments()[0];
    if (first & 0xfe00) == 0xfc00 {
        return AddressKind::Private;
    }
    // 2001:db8::/32 is documentation.
    if first == 0x2001 && ip.segments()[1] == 0x0db8 {
        return AddressKind::Unknown;
    }
    // Global unicast is 2000::/3.
    if (first & 0xe000) == 0x2000 {
        return AddressKind::Public;
    }
    AddressKind::Unknown
}

/// The address with everything after the first octet (IPv4) or first group
/// (IPv6) hidden, for output that may be shared, such as `100.x.x.x`.
pub fn masked(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(ip) => format!("{}.x.x.x", ip.octets()[0]),
        IpAddr::V6(ip) => format!("{:x}:…", ip.segments()[0]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(s: &str) -> AddressKind {
        classify(s.parse().unwrap())
    }

    #[test]
    fn private_ranges_are_double_nat() {
        for ip in ["10.0.0.1", "10.255.255.254", "172.16.0.1", "172.31.255.1", "192.168.1.1"] {
            assert_eq!(kind(ip), AddressKind::Private, "{ip}");
        }
        assert_eq!(kind("fd12:3456::1"), AddressKind::Private);
    }

    #[test]
    fn edges_of_private_ranges_are_public() {
        assert_eq!(kind("172.15.255.255"), AddressKind::Public);
        assert_eq!(kind("172.32.0.0"), AddressKind::Public);
        assert_eq!(kind("11.0.0.1"), AddressKind::Public);
        assert_eq!(kind("192.169.0.1"), AddressKind::Public);
    }

    #[test]
    fn shared_address_space_is_carrier_nat() {
        assert_eq!(kind("100.64.0.0"), AddressKind::CarrierNat);
        assert_eq!(kind("100.127.255.255"), AddressKind::CarrierNat);
        assert_eq!(kind("100.63.255.255"), AddressKind::Public);
        assert_eq!(kind("100.128.0.0"), AddressKind::Public);
        assert_eq!(kind("192.0.0.2"), AddressKind::CarrierNat);
    }

    #[test]
    fn nothing_useful_is_unknown() {
        for ip in [
            "0.0.0.0",
            "127.0.0.1",
            "169.254.3.4",
            "224.0.0.1",
            "255.255.255.255",
            "240.0.0.1",
            "192.0.2.10",
            "198.51.100.1",
            "203.0.113.9",
            "198.18.0.1",
            "::",
            "::1",
            "fe80::1",
            "2001:db8::1",
        ] {
            assert_eq!(kind(ip), AddressKind::Unknown, "{ip}");
        }
    }

    #[test]
    fn public_addresses() {
        assert_eq!(kind("8.8.8.8"), AddressKind::Public);
        assert_eq!(kind("81.2.69.160"), AddressKind::Public);
        assert_eq!(kind("2a00:1450:4009::1"), AddressKind::Public);
        assert_eq!(kind("::ffff:10.1.2.3"), AddressKind::Private);
    }

    #[test]
    fn masking_keeps_only_the_first_octet() {
        assert_eq!(masked("10.1.2.3".parse().unwrap()), "10.x.x.x");
        assert_eq!(masked("2a00:1450::1".parse().unwrap()), "2a00:…");
    }
}
