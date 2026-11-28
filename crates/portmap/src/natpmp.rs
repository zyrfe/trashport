//! NAT-PMP (RFC 6886): a 12-byte UDP request to the gateway on port 5351.
//!
//! Both directions are encoded here, so the loopback [`crate::fake`] gateway
//! speaks the same bytes the client does.

use std::net::Ipv4Addr;

/// The gateway's NAT-PMP and PCP port.
pub const PORT: u16 = 5351;

const VERSION: u8 = 0;
const OP_EXTERNAL: u8 = 0;
const OP_MAP_UDP: u8 = 1;
const RESPONSE: u8 = 128;

/// A request from a client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// What is your outside address?
    ExternalAddress,
    /// Map UDP `external` on the gateway to `internal` on the sender for
    /// `lifetime` seconds. Lifetime 0 deletes the mapping (with external 0,
    /// every mapping of the internal port).
    MapUdp {
        internal: u16,
        external: u16,
        lifetime: u32,
    },
}

/// A gateway's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Response {
    ExternalAddress {
        epoch: u32,
        ip: Ipv4Addr,
    },
    MapUdp {
        epoch: u32,
        internal: u16,
        external: u16,
        lifetime: u32,
    },
}

/// NAT-PMP result codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResultCode {
    Success,
    UnsupportedVersion,
    /// The gateway supports NAT-PMP but has it turned off, or refuses this
    /// client.
    NotAuthorized,
    /// The gateway has no outside address right now (no DHCP lease).
    NetworkFailure,
    /// No ports left.
    OutOfResources,
    UnsupportedOpcode,
    Other(u16),
}

impl ResultCode {
    pub fn from_u16(code: u16) -> Self {
        match code {
            0 => ResultCode::Success,
            1 => ResultCode::UnsupportedVersion,
            2 => ResultCode::NotAuthorized,
            3 => ResultCode::NetworkFailure,
            4 => ResultCode::OutOfResources,
            5 => ResultCode::UnsupportedOpcode,
            other => ResultCode::Other(other),
        }
    }

    pub fn to_u16(self) -> u16 {
        match self {
            ResultCode::Success => 0,
            ResultCode::UnsupportedVersion => 1,
            ResultCode::NotAuthorized => 2,
            ResultCode::NetworkFailure => 3,
            ResultCode::OutOfResources => 4,
            ResultCode::UnsupportedOpcode => 5,
            ResultCode::Other(other) => other,
        }
    }
}

/// Why bytes from the gateway are not a usable answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    TooShort,
    /// Not version 0: a PCP-only gateway answers with its own version.
    Version(u8),
    /// A request, or a response to another opcode.
    UnexpectedOpcode(u8),
    /// The gateway answered with an error.
    Failed(ResultCode),
}

impl Request {
    pub fn encode(&self) -> Vec<u8> {
        match *self {
            Request::ExternalAddress => vec![VERSION, OP_EXTERNAL],
            Request::MapUdp {
                internal,
                external,
                lifetime,
            } => {
                let mut out = vec![VERSION, OP_MAP_UDP, 0, 0];
                out.extend_from_slice(&internal.to_be_bytes());
                out.extend_from_slice(&external.to_be_bytes());
                out.extend_from_slice(&lifetime.to_be_bytes());
                out
            }
        }
    }

    /// Reads a request, as a gateway does. `None` for anything else.
    pub fn decode(buf: &[u8]) -> Option<Self> {
        match buf {
            [VERSION, OP_EXTERNAL, ..] => Some(Request::ExternalAddress),
            [VERSION, OP_MAP_UDP, _, _, rest @ ..] if rest.len() >= 8 => Some(Request::MapUdp {
                internal: u16::from_be_bytes([rest[0], rest[1]]),
                external: u16::from_be_bytes([rest[2], rest[3]]),
                lifetime: u32::from_be_bytes([rest[4], rest[5], rest[6], rest[7]]),
            }),
            _ => None,
        }
    }

    /// The opcode its response carries.
    pub fn response_opcode(&self) -> u8 {
        RESPONSE
            + match self {
                Request::ExternalAddress => OP_EXTERNAL,
                Request::MapUdp { .. } => OP_MAP_UDP,
            }
    }
}

impl Response {
    /// Encodes a response, as a gateway does.
    pub fn encode(&self, result: ResultCode) -> Vec<u8> {
        let (op, epoch) = match *self {
            Response::ExternalAddress { epoch, .. } => (OP_EXTERNAL, epoch),
            Response::MapUdp { epoch, .. } => (OP_MAP_UDP, epoch),
        };
        let mut out = vec![VERSION, RESPONSE + op];
        out.extend_from_slice(&result.to_u16().to_be_bytes());
        out.extend_from_slice(&epoch.to_be_bytes());
        match *self {
            Response::ExternalAddress { ip, .. } => out.extend_from_slice(&ip.octets()),
            Response::MapUdp {
                internal,
                external,
                lifetime,
                ..
            } => {
                out.extend_from_slice(&internal.to_be_bytes());
                out.extend_from_slice(&external.to_be_bytes());
                out.extend_from_slice(&lifetime.to_be_bytes());
            }
        }
        out
    }

    /// Reads the answer to a request with response opcode `expect`.
    pub fn decode(buf: &[u8], expect: u8) -> Result<Self, DecodeError> {
        if buf.len() < 2 {
            return Err(DecodeError::TooShort);
        }
        if buf[0] != VERSION {
            return Err(DecodeError::Version(buf[0]));
        }
        if buf[1] != expect {
            return Err(DecodeError::UnexpectedOpcode(buf[1]));
        }
        if buf.len() < 4 {
            return Err(DecodeError::TooShort);
        }
        let result = ResultCode::from_u16(u16::from_be_bytes([buf[2], buf[3]]));
        if result != ResultCode::Success {
            return Err(DecodeError::Failed(result));
        }
        let word = |at: usize| u32::from_be_bytes([buf[at], buf[at + 1], buf[at + 2], buf[at + 3]]);
        let half = |at: usize| u16::from_be_bytes([buf[at], buf[at + 1]]);
        match expect - RESPONSE {
            OP_EXTERNAL if buf.len() >= 12 => Ok(Response::ExternalAddress {
                epoch: word(4),
                ip: Ipv4Addr::new(buf[8], buf[9], buf[10], buf[11]),
            }),
            OP_MAP_UDP if buf.len() >= 16 => Ok(Response::MapUdp {
                epoch: word(4),
                internal: half(8),
                external: half(10),
                lifetime: word(12),
            }),
            OP_EXTERNAL | OP_MAP_UDP => Err(DecodeError::TooShort),
            _ => Err(DecodeError::UnexpectedOpcode(buf[1])),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_address_request_is_two_bytes() {
        assert_eq!(Request::ExternalAddress.encode(), [0, 0]);
    }

    #[test]
    fn map_request_layout() {
        let bytes = Request::MapUdp {
            internal: 7777,
            external: 40001,
            lifetime: 120,
        }
        .encode();
        assert_eq!(
            bytes,
            [0, 1, 0, 0, 0x1e, 0x61, 0x9c, 0x41, 0, 0, 0, 120],
            "version, opcode 1 (UDP), reserved, ports and lifetime big-endian"
        );
        assert_eq!(
            Request::decode(&bytes),
            Some(Request::MapUdp {
                internal: 7777,
                external: 40001,
                lifetime: 120
            })
        );
    }

    #[test]
    fn external_address_response_round_trips() {
        let response = Response::ExternalAddress {
            epoch: 1234,
            ip: Ipv4Addr::new(100, 70, 1, 2),
        };
        let bytes = response.encode(ResultCode::Success);
        assert_eq!(bytes.len(), 12);
        assert_eq!(&bytes[..4], [0, 128, 0, 0]);
        assert_eq!(Response::decode(&bytes, 128), Ok(response));
    }

    #[test]
    fn map_response_round_trips() {
        let response = Response::MapUdp {
            epoch: 9,
            internal: 7777,
            external: 7778,
            lifetime: 3600,
        };
        let bytes = response.encode(ResultCode::Success);
        assert_eq!(bytes.len(), 16);
        assert_eq!(Response::decode(&bytes, 129), Ok(response));
    }

    #[test]
    fn errors_are_reported_before_the_body() {
        let mut bytes = vec![0, 129, 0, 2];
        assert_eq!(
            Response::decode(&bytes, 129),
            Err(DecodeError::Failed(ResultCode::NotAuthorized))
        );
        bytes[3] = 1;
        assert_eq!(
            Response::decode(&bytes, 129),
            Err(DecodeError::Failed(ResultCode::UnsupportedVersion))
        );
    }

    #[test]
    fn malformed_answers_are_rejected() {
        assert_eq!(Response::decode(&[0], 128), Err(DecodeError::TooShort));
        assert_eq!(Response::decode(&[2, 128, 0, 0], 128), Err(DecodeError::Version(2)));
        assert_eq!(
            Response::decode(&[0, 129, 0, 0], 128),
            Err(DecodeError::UnexpectedOpcode(129))
        );
        assert_eq!(Response::decode(&[0, 128, 0, 0, 0, 0], 128), Err(DecodeError::TooShort));
        assert_eq!(Request::decode(&[0, 1, 0, 0, 1]), None);
        assert_eq!(Request::decode(&[1, 0]), None);
    }
}
