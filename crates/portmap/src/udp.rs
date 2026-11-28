//! NAT-PMP and PCP over UDP: send, wait, resend with doubling waits.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

use crate::natpmp::{self, DecodeError as PmpDecode, Request, Response};
use crate::pcp::{self, DecodeError as PcpDecode, MapRequest as PcpRequest, MapResponse};
use crate::{Config, Failure, Handle, Lease, MapRequest, Mapping, Method, Refusal};

/// First wait for an answer; doubled on each resend (RFC 6886 §3.1).
const FIRST_WAIT: Duration = Duration::from_millis(250);

/// No answer, or the gateway's port is closed (an ICMP "port unreachable"
/// arrives as a refused connection on a connected socket).
#[derive(Debug)]
pub(crate) enum Silence {
    NoAnswer,
    Closed,
    /// No network, or no route to the gateway.
    Io,
}

impl From<Silence> for Failure {
    fn from(_: Silence) -> Self {
        Failure::NoGateway
    }
}

/// Sends `request` to `gateway` until `accept` takes an answer or `budget`
/// runs out. `accept` returns `None` for packets that are not the answer.
pub(crate) fn exchange<T>(
    gateway: SocketAddr,
    request: &[u8],
    budget: Duration,
    mut accept: impl FnMut(&[u8]) -> Option<T>,
) -> Result<T, Silence> {
    let bind: SocketAddr = match gateway {
        SocketAddr::V4(_) => (Ipv4Addr::UNSPECIFIED, 0).into(),
        SocketAddr::V6(_) => (std::net::Ipv6Addr::UNSPECIFIED, 0).into(),
    };
    let socket = UdpSocket::bind(bind).map_err(|_| Silence::Io)?;
    socket.connect(gateway).map_err(|_| Silence::Io)?;
    let deadline = Instant::now() + budget;
    let mut wait = FIRST_WAIT;
    let mut buf = [0u8; 1100];
    loop {
        let now = Instant::now();
        if now >= deadline {
            return Err(Silence::NoAnswer);
        }
        match socket.send(request) {
            Ok(_) => {}
            Err(err) if err.kind() == ErrorKind::ConnectionRefused => return Err(Silence::Closed),
            Err(_) => return Err(Silence::Io),
        }
        let attempt_end = (now + wait).min(deadline);
        loop {
            let left = attempt_end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            socket
                .set_read_timeout(Some(left.max(Duration::from_millis(1))))
                .map_err(|_| Silence::Io)?;
            match socket.recv(&mut buf) {
                Ok(len) => {
                    if let Some(answer) = accept(&buf[..len]) {
                        return Ok(answer);
                    }
                }
                Err(err) if matches!(err.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    break;
                }
                Err(err) if err.kind() == ErrorKind::ConnectionRefused => {
                    return Err(Silence::Closed);
                }
                Err(err) if err.kind() == ErrorKind::Interrupted => {}
                Err(_) => return Err(Silence::Io),
            }
        }
        wait *= 2;
    }
}

/// NAT-PMP's own failures, plus "this is a PCP-only gateway".
pub(crate) enum PmpError {
    PcpOnly,
    Failed(Failure),
}

fn pmp_refusal(code: natpmp::ResultCode) -> PmpError {
    use natpmp::ResultCode as C;
    match code {
        C::UnsupportedVersion => PmpError::PcpOnly,
        C::NotAuthorized => PmpError::Failed(Failure::Refused(Refusal::NotAuthorized)),
        C::NetworkFailure | C::OutOfResources => {
            PmpError::Failed(Failure::Refused(Refusal::NoResources))
        }
        other => PmpError::Failed(Failure::Refused(Refusal::Other(format!(
            "NAT-PMP result {}",
            other.to_u16()
        )))),
    }
}

fn pmp_request(
    gateway: SocketAddr,
    request: Request,
    config: &Config,
) -> Result<Response, PmpError> {
    let expect = request.response_opcode();
    let answer = exchange(gateway, &request.encode(), config.request_timeout, |buf| {
        match Response::decode(buf, expect) {
            Err(PmpDecode::UnexpectedOpcode(_)) | Err(PmpDecode::TooShort) => None,
            other => Some(other),
        }
    })
    .map_err(|silence| PmpError::Failed(silence.into()))?;
    match answer {
        Ok(response) => Ok(response),
        Err(PmpDecode::Version(_)) => Err(PmpError::PcpOnly),
        Err(PmpDecode::Failed(code)) => Err(pmp_refusal(code)),
        Err(other) => Err(PmpError::Failed(Failure::Refused(Refusal::Other(format!(
            "unreadable NAT-PMP answer: {other:?}"
        ))))),
    }
}

/// The gateway's outside address over NAT-PMP.
pub(crate) fn natpmp_external(gateway: SocketAddr, config: &Config) -> Result<IpAddr, Failure> {
    match pmp_request(gateway, Request::ExternalAddress, config) {
        Ok(Response::ExternalAddress { ip, .. }) => Ok(ip.into()),
        Ok(_) => Err(Failure::Refused(Refusal::Other("wrong NAT-PMP answer".into()))),
        Err(PmpError::PcpOnly) => Err(Failure::Refused(Refusal::Other(
            "the router only speaks PCP".into(),
        ))),
        Err(PmpError::Failed(failure)) => Err(failure),
    }
}

fn gateway_ipv4(gateway: SocketAddr) -> Ipv4Addr {
    match gateway.ip() {
        IpAddr::V4(ip) => ip,
        IpAddr::V6(ip) => ip.to_ipv4_mapped().unwrap_or(Ipv4Addr::UNSPECIFIED),
    }
}

fn local_toward(gateway: SocketAddr) -> Ipv4Addr {
    crate::local_ipv4_toward(gateway_ipv4(gateway)).unwrap_or(Ipv4Addr::UNSPECIFIED)
}

pub(crate) fn natpmp_map(
    gateway: SocketAddr,
    request: &MapRequest,
    config: &Config,
) -> Result<Mapping, PmpError> {
    // Ask the outside address first: it is the cheap request, and the one
    // that says whether NAT-PMP is there at all.
    let external_ip = match pmp_request(gateway, Request::ExternalAddress, config) {
        Ok(Response::ExternalAddress { ip, .. }) => Some(IpAddr::V4(ip)),
        Ok(_) => None,
        // No outside address right now: a mapping can still be made.
        Err(PmpError::Failed(Failure::Refused(Refusal::NoResources))) => None,
        Err(err) => return Err(err),
    };
    let asked = Request::MapUdp {
        internal: request.local_port,
        external: request.preferred_external(),
        lifetime: request.lease_secs(),
    };
    match pmp_request(gateway, asked, config)? {
        Response::MapUdp {
            external, lifetime, ..
        } if lifetime > 0 && external != 0 => Ok(Mapping {
            method: Method::NatPmp,
            gateway: gateway.ip(),
            local: SocketAddrV4::new(local_toward(gateway), request.local_port),
            external_ip,
            external_port: external,
            lease: Lease::Finite(Duration::from_secs(lifetime.into())),
            granted: Instant::now(),
            request: request.clone(),
            handle: Handle::NatPmp(gateway),
        }),
        _ => Err(PmpError::Failed(Failure::Refused(Refusal::Other(
            "the router granted no lease".into(),
        )))),
    }
}

pub(crate) fn natpmp_unmap(gateway: SocketAddr, local_port: u16, config: &Config) -> Result<(), Failure> {
    let delete = Request::MapUdp {
        internal: local_port,
        external: 0,
        lifetime: 0,
    };
    match pmp_request(gateway, delete, config) {
        Ok(_) => Ok(()),
        Err(PmpError::PcpOnly) => Err(Failure::Refused(Refusal::Other(
            "the router stopped speaking NAT-PMP".into(),
        ))),
        Err(PmpError::Failed(failure)) => Err(failure),
    }
}

/// Twelve bytes no other request of ours shares. Not secret.
pub(crate) fn nonce() -> [u8; 12] {
    let mut out = [0u8; 12];
    for chunk in out.chunks_mut(8) {
        let mut hasher = RandomState::new().build_hasher();
        hasher.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default(),
        );
        let bytes = hasher.finish().to_be_bytes();
        chunk.copy_from_slice(&bytes[..chunk.len()]);
    }
    out
}

fn pcp_refusal(code: pcp::ResultCode) -> Failure {
    use pcp::ResultCode as C;
    Failure::Refused(match code {
        C::NotAuthorized => Refusal::NotAuthorized,
        C::NoResources | C::NetworkFailure | C::CannotProvideExternal => Refusal::NoResources,
        other => Refusal::Other(format!("PCP {other:?}")),
    })
}

fn pcp_request(
    gateway: SocketAddr,
    request: PcpRequest,
    config: &Config,
) -> Result<MapResponse, Failure> {
    let answer = exchange(gateway, &request.encode(), config.request_timeout, |buf| {
        match MapResponse::decode(buf, &request.nonce) {
            Err(PcpDecode::NonceMismatch)
            | Err(PcpDecode::UnexpectedOpcode(_))
            | Err(PcpDecode::TooShort) => None,
            other => Some(other),
        }
    })?;
    match answer {
        Ok(response) => Ok(response),
        Err(PcpDecode::Version(_)) => Err(Failure::Refused(Refusal::Other(
            "the router does not speak PCP".into(),
        ))),
        Err(PcpDecode::Failed(code)) => Err(pcp_refusal(code)),
        Err(other) => Err(Failure::Refused(Refusal::Other(format!(
            "unreadable PCP answer: {other:?}"
        )))),
    }
}

pub(crate) fn pcp_map(
    gateway: SocketAddr,
    request: &MapRequest,
    config: &Config,
    nonce: Option<[u8; 12]>,
) -> Result<Mapping, Failure> {
    let client = local_toward(gateway);
    let asked = PcpRequest {
        client,
        nonce: nonce.unwrap_or_else(self::nonce),
        internal: request.local_port,
        external: request.preferred_external(),
        lifetime: request.lease_secs(),
    };
    let response = pcp_request(gateway, asked, config)?;
    if response.lifetime == 0 || response.external == 0 {
        return Err(Failure::Refused(Refusal::Other(
            "the router granted no lease".into(),
        )));
    }
    let external_ip = Some(response.external_ip).filter(|ip| !ip.is_unspecified());
    Ok(Mapping {
        method: Method::Pcp,
        gateway: gateway.ip(),
        local: SocketAddrV4::new(client, request.local_port),
        external_ip,
        external_port: response.external,
        lease: Lease::Finite(Duration::from_secs(response.lifetime.into())),
        granted: Instant::now(),
        request: request.clone(),
        handle: Handle::Pcp {
            gateway,
            nonce: asked.nonce,
        },
    })
}

pub(crate) fn pcp_unmap(
    gateway: SocketAddr,
    mapping: &Mapping,
    nonce: [u8; 12],
    config: &Config,
) -> Result<(), Failure> {
    let delete = PcpRequest {
        client: *mapping.local.ip(),
        nonce,
        internal: mapping.request.local_port,
        external: mapping.external_port,
        lifetime: 0,
    };
    pcp_request(gateway, delete, config).map(|_| ())
}

pub(crate) fn pcp_announce(gateway: SocketAddr, config: &Config) -> Result<(), Failure> {
    let request = pcp::encode_announce(local_toward(gateway));
    let answer = exchange(gateway, &request, config.request_timeout, |buf| {
        match pcp::decode_announce(buf) {
            Err(PcpDecode::UnexpectedOpcode(_)) | Err(PcpDecode::TooShort) => None,
            other => Some(other),
        }
    })?;
    match answer {
        Ok(()) => Ok(()),
        Err(PcpDecode::Version(_)) => Err(Failure::Refused(Refusal::Other(
            "the router answered in NAT-PMP, not PCP".into(),
        ))),
        Err(PcpDecode::Failed(code)) => Err(pcp_refusal(code)),
        Err(other) => Err(Failure::Refused(Refusal::Other(format!("{other:?}")))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nonces_differ() {
        assert_ne!(nonce(), nonce());
    }

    #[test]
    fn a_closed_port_is_silence_not_a_hang() {
        // Nothing listens on this freshly freed port.
        let port = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .local_addr()
            .unwrap();
        let started = Instant::now();
        let result = exchange(port, &[0, 0], Duration::from_millis(600), |_| Some(()));
        assert!(matches!(result, Err(Silence::Closed) | Err(Silence::NoAnswer)));
        assert!(started.elapsed() < Duration::from_secs(2));
    }
}
