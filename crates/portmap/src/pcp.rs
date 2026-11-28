//! PCP (RFC 6887), NAT-PMP's successor on the same port: just the MAP and
//! ANNOUNCE opcodes, for IPv4 UDP mappings.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

const VERSION: u8 = 2;
const OP_ANNOUNCE: u8 = 0;
const OP_MAP: u8 = 1;
const RESPONSE_BIT: u8 = 0x80;
const UDP: u8 = 17;
const HEADER: usize = 24;
const MAP_BODY: usize = 36;

/// A MAP request: map UDP `internal` on `client` for `lifetime` seconds,
/// preferably at `external`. Lifetime 0 deletes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MapRequest {
    pub client: Ipv4Addr,
    pub nonce: [u8; 12],
    pub internal: u16,
    pub external: u16,
    pub lifetime: u32,
}

/// A successful MAP answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MapResponse {
    pub lifetime: u32,
    pub epoch: u32,
    pub nonce: [u8; 12],
    pub internal: u16,
    pub external: u16,
    pub external_ip: IpAddr,
}

/// PCP result codes this crate tells apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResultCode {
    Success,
    UnsupportedVersion,
    NotAuthorized,
    MalformedRequest,
    UnsupportedOpcode,
    NetworkFailure,
    NoResources,
    CannotProvideExternal,
    AddressMismatch,
    Other(u8),
}

impl ResultCode {
    pub fn from_u8(code: u8) -> Self {
        match code {
            0 => ResultCode::Success,
            1 => ResultCode::UnsupportedVersion,
            2 => ResultCode::NotAuthorized,
            3 => ResultCode::MalformedRequest,
            4 => ResultCode::UnsupportedOpcode,
            7 => ResultCode::NetworkFailure,
            8 => ResultCode::NoResources,
            11 => ResultCode::CannotProvideExternal,
            12 => ResultCode::AddressMismatch,
            other => ResultCode::Other(other),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    TooShort,
    /// Version 0 is a NAT-PMP gateway saying it does not speak PCP.
    Version(u8),
    UnexpectedOpcode(u8),
    /// The answer is for another request.
    NonceMismatch,
    Failed(ResultCode),
}

fn mapped(ip: Ipv4Addr) -> [u8; 16] {
    ip.to_ipv6_mapped().octets()
}

fn header(opcode: u8, lifetime: u32, client: Ipv4Addr) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER + MAP_BODY);
    out.extend_from_slice(&[VERSION, opcode, 0, 0]);
    out.extend_from_slice(&lifetime.to_be_bytes());
    out.extend_from_slice(&mapped(client));
    out
}

/// An ANNOUNCE request: does a PCP server answer here?
pub fn encode_announce(client: Ipv4Addr) -> Vec<u8> {
    header(OP_ANNOUNCE, 0, client)
}

/// Whether bytes are a successful ANNOUNCE answer.
pub fn decode_announce(buf: &[u8]) -> Result<(), DecodeError> {
    check_header(buf, OP_ANNOUNCE).map(|_| ())
}

impl MapRequest {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = header(OP_MAP, self.lifetime, self.client);
        out.extend_from_slice(&self.nonce);
        out.extend_from_slice(&[UDP, 0, 0, 0]);
        out.extend_from_slice(&self.internal.to_be_bytes());
        out.extend_from_slice(&self.external.to_be_bytes());
        // No preferred outside address: the IPv4-mapped all-zeros address.
        out.extend_from_slice(&mapped(Ipv4Addr::UNSPECIFIED));
        out
    }
}

/// Checks a response header and returns its lifetime and epoch.
fn check_header(buf: &[u8], opcode: u8) -> Result<(u32, u32), DecodeError> {
    if buf.len() < 4 {
        return Err(DecodeError::TooShort);
    }
    if buf[0] != VERSION {
        return Err(DecodeError::Version(buf[0]));
    }
    if buf[1] != RESPONSE_BIT | opcode {
        return Err(DecodeError::UnexpectedOpcode(buf[1]));
    }
    let result = ResultCode::from_u8(buf[3]);
    if result != ResultCode::Success {
        return Err(DecodeError::Failed(result));
    }
    if buf.len() < HEADER {
        return Err(DecodeError::TooShort);
    }
    let word = |at: usize| u32::from_be_bytes([buf[at], buf[at + 1], buf[at + 2], buf[at + 3]]);
    Ok((word(4), word(8)))
}

impl MapResponse {
    /// Reads the answer to a MAP request sent with `nonce`.
    pub fn decode(buf: &[u8], nonce: &[u8; 12]) -> Result<Self, DecodeError> {
        let (lifetime, epoch) = check_header(buf, OP_MAP)?;
        if buf.len() < HEADER + MAP_BODY {
            return Err(DecodeError::TooShort);
        }
        let body = &buf[HEADER..HEADER + MAP_BODY];
        if &body[..12] != nonce {
            return Err(DecodeError::NonceMismatch);
        }
        let mut ip = [0u8; 16];
        ip.copy_from_slice(&body[20..36]);
        let ip = Ipv6Addr::from(ip);
        Ok(MapResponse {
            lifetime,
            epoch,
            nonce: *nonce,
            internal: u16::from_be_bytes([body[16], body[17]]),
            external: u16::from_be_bytes([body[18], body[19]]),
            external_ip: match ip.to_ipv4_mapped() {
                Some(v4) => IpAddr::V4(v4),
                None => IpAddr::V6(ip),
            },
        })
    }

    /// Encodes a response, as a gateway does. For tests.
    pub fn encode(&self, result: u8) -> Vec<u8> {
        let mut out = vec![VERSION, RESPONSE_BIT | OP_MAP, 0, result];
        out.extend_from_slice(&self.lifetime.to_be_bytes());
        out.extend_from_slice(&self.epoch.to_be_bytes());
        out.extend_from_slice(&[0; 12]);
        out.extend_from_slice(&self.nonce);
        out.extend_from_slice(&[UDP, 0, 0, 0]);
        out.extend_from_slice(&self.internal.to_be_bytes());
        out.extend_from_slice(&self.external.to_be_bytes());
        let ip = match self.external_ip {
            IpAddr::V4(v4) => v4.to_ipv6_mapped(),
            IpAddr::V6(v6) => v6,
        };
        out.extend_from_slice(&ip.octets());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONCE: [u8; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

    #[test]
    fn map_request_layout() {
        let bytes = MapRequest {
            client: Ipv4Addr::new(192, 168, 1, 20),
            nonce: NONCE,
            internal: 7777,
            external: 7777,
            lifetime: 120,
        }
        .encode();
        assert_eq!(bytes.len(), 60);
        assert_eq!(&bytes[..4], [2, 1, 0, 0], "version 2, MAP request");
        assert_eq!(&bytes[4..8], 120u32.to_be_bytes());
        assert_eq!(&bytes[8..24], Ipv4Addr::new(192, 168, 1, 20).to_ipv6_mapped().octets());
        assert_eq!(&bytes[24..36], NONCE);
        assert_eq!(bytes[36], 17, "UDP");
        assert_eq!(&bytes[40..44], [0x1e, 0x61, 0x1e, 0x61]);
        assert_eq!(&bytes[44..60], Ipv4Addr::UNSPECIFIED.to_ipv6_mapped().octets());
    }

    #[test]
    fn map_response_round_trips() {
        let response = MapResponse {
            lifetime: 7200,
            epoch: 55,
            nonce: NONCE,
            internal: 7777,
            external: 40000,
            external_ip: "100.80.1.2".parse().unwrap(),
        };
        let bytes = response.encode(0);
        assert_eq!(bytes.len(), 60);
        assert_eq!(MapResponse::decode(&bytes, &NONCE), Ok(response));
    }

    #[test]
    fn errors_and_strangers_are_rejected() {
        let response = MapResponse {
            lifetime: 0,
            epoch: 0,
            nonce: NONCE,
            internal: 1,
            external: 1,
            external_ip: "1.2.3.4".parse().unwrap(),
        };
        assert_eq!(
            MapResponse::decode(&response.encode(2), &NONCE),
            Err(DecodeError::Failed(ResultCode::NotAuthorized))
        );
        assert_eq!(
            MapResponse::decode(&response.encode(0), &[0; 12]),
            Err(DecodeError::NonceMismatch)
        );
        // A NAT-PMP gateway's "unsupported version".
        assert_eq!(MapResponse::decode(&[0, 129, 0, 1], &NONCE), Err(DecodeError::Version(0)));
        assert_eq!(MapResponse::decode(&[2, 0x81, 0, 0], &NONCE), Err(DecodeError::TooShort));
    }

    #[test]
    fn announce() {
        let bytes = encode_announce(Ipv4Addr::new(10, 0, 0, 2));
        assert_eq!(bytes.len(), 24);
        assert_eq!(&bytes[..2], [2, 0]);
        let mut answer = vec![2, 0x80, 0, 0];
        answer.resize(24, 0);
        assert_eq!(decode_announce(&answer), Ok(()));
        answer[3] = 1;
        assert_eq!(
            decode_announce(&answer),
            Err(DecodeError::Failed(ResultCode::UnsupportedVersion))
        );
    }
}
