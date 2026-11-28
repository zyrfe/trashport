//! Join codes: one paste-able string that says how to reach a host and
//! carries the session secret that lets a client in.
//!
//! `TP1-` then Crockford base32 (no I, L, O or U; read case-insensitively,
//! with I and L read as 1 and O as 0), in dash-separated groups of five,
//! for example `TP1-0G1KM-...`. The bytes are:
//!
//! | bytes | what |
//! |---|---|
//! | 1 | route kind: 1 UDP over IPv4, 2 UDP over IPv6 (a Steam lobby later) |
//! | 2 | build tag: [`crate::PROTOCOL_ID`] folded to 16 bits |
//! | 16 | session secret |
//! | 6 or 18 | the route: address and port |
//! | 4 | CRC-32 of `TP1` and everything above |
//!
//! A UDP code over IPv4 is 47 characters plus dashes. A damaged paste fails
//! the checksum; a code from another build fails the build tag. Both are
//! caught before anything is sent.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::str::FromStr;

use bevy_replicon_renet::netcode::{NETCODE_KEY_BYTES, generate_random_bytes};

use crate::PROTOCOL_ID;

/// Prefix and format version: `TP` and one digit.
pub const CODE_PREFIX: &str = "TP1";
const PREFIX_LETTERS: &str = "TP";
const VERSION: u32 = 1;

const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const GROUP: usize = 5;

const KIND_UDP_V4: u8 = 1;
const KIND_UDP_V6: u8 = 2;

/// Separates this key derivation from any other use of BLAKE3.
const KEY_CONTEXT: &str = "trashport 2026-11 netcode session key v1";

/// A hosted session's secret. Whoever knows it can make a connect token
/// the host accepts, so it travels only inside a join code. Debug output
/// hides it.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct SessionSecret([u8; 16]);

impl SessionSecret {
    pub const LEN: usize = 16;

    /// A new secret from the operating system's random source.
    pub fn random() -> Self {
        Self(generate_random_bytes::<16>())
    }

    pub fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    pub fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }

    /// The netcode private key: both sides derive it from the secret, so
    /// a client mints its own connect token and no matchmaker is needed.
    pub fn netcode_key(&self) -> [u8; NETCODE_KEY_BYTES] {
        blake3::derive_key(KEY_CONTEXT, &self.0)
    }
}

impl fmt::Debug for SessionSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SessionSecret(hidden)")
    }
}

/// How to reach a host. Room for more ways: a Steam lobby id goes here,
/// as a new kind byte in the code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum HostRoute {
    /// Netcode over UDP at this address.
    Udp(SocketAddr),
}

impl fmt::Display for HostRoute {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HostRoute::Udp(addr) => write!(f, "UDP {addr}"),
        }
    }
}

/// Everything a client needs to join a host.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct JoinCode {
    pub route: HostRoute,
    pub secret: SessionSecret,
}

impl fmt::Debug for JoinCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JoinCode")
            .field("route", &self.route)
            .finish_non_exhaustive()
    }
}

/// Why a pasted code was not accepted. [`JoinCodeError::message`] says it
/// in plain words for a join screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JoinCodeError {
    Empty,
    /// It does not start with `TP` and a version: an address, or something
    /// else pasted by mistake.
    NotACode,
    /// A `TP` code of a format version this build cannot read.
    UnknownVersion(u32),
    /// A character that is not in the code alphabet.
    BadCharacter(char),
    /// Too short, too long, or the checksum does not match: a damaged paste.
    Damaged,
    /// A well-formed code from a build with a different wire format.
    OtherBuild { code: u16, ours: u16 },
    /// A way of reaching the host this build does not support.
    UnsupportedRoute(u8),
}

impl JoinCodeError {
    pub fn message(&self) -> String {
        match self {
            JoinCodeError::Empty => "Paste the join code the host gave you.".into(),
            JoinCodeError::NotACode => format!(
                "That is not a join code. Ask the host for theirs: it starts with {CODE_PREFIX}-."
            ),
            JoinCodeError::UnknownVersion(v) if *v > VERSION => {
                "That code is from a newer version of Trashport. Update the game and try again."
                    .into()
            }
            JoinCodeError::UnknownVersion(_) => {
                "That code is from an older version of Trashport. Ask the host for a new one."
                    .into()
            }
            JoinCodeError::BadCharacter(c) => format!(
                "The code has a character that does not belong in it ({c:?}). Copy it again from \
                 the host."
            ),
            JoinCodeError::Damaged => {
                "The code is damaged: part of it is missing or mistyped. Copy it again from the host."
                    .into()
            }
            JoinCodeError::OtherBuild { .. } => {
                "That code is from a different version of Trashport. You and the host need the same \
                 version."
                    .into()
            }
            JoinCodeError::UnsupportedRoute(_) => {
                "That code needs a way of connecting this version of Trashport does not have. \
                 Update the game and try again."
                    .into()
            }
        }
    }
}

impl fmt::Display for JoinCodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for JoinCodeError {}

/// This build's tag: the protocol id folded to 16 bits.
pub fn build_tag() -> u16 {
    fold(PROTOCOL_ID)
}

fn fold(id: u64) -> u16 {
    (id ^ (id >> 16) ^ (id >> 32) ^ (id >> 48)) as u16
}

impl JoinCode {
    pub fn new(route: HostRoute, secret: SessionSecret) -> Self {
        Self { route, secret }
    }

    /// A UDP code for `addr`.
    pub fn udp(addr: SocketAddr, secret: SessionSecret) -> Self {
        Self::new(HostRoute::Udp(addr), secret)
    }

    /// The code as text, ready to paste.
    pub fn encode(&self) -> String {
        self.encode_tagged(build_tag())
    }

    /// As [`JoinCode::encode`], tagged with another build's fold of the
    /// protocol id: for tests and tools that need a code from another build.
    pub fn encode_tagged(&self, tag: u16) -> String {
        let mut bytes = Vec::with_capacity(48);
        match self.route {
            HostRoute::Udp(addr) => {
                bytes.push(match addr.ip() {
                    IpAddr::V4(_) => KIND_UDP_V4,
                    IpAddr::V6(_) => KIND_UDP_V6,
                });
                bytes.extend_from_slice(&tag.to_be_bytes());
                bytes.extend_from_slice(&self.secret.0);
                match addr.ip() {
                    IpAddr::V4(ip) => bytes.extend_from_slice(&ip.octets()),
                    IpAddr::V6(ip) => bytes.extend_from_slice(&ip.octets()),
                }
                bytes.extend_from_slice(&addr.port().to_be_bytes());
            }
        }
        let crc = checksum(&bytes);
        bytes.extend_from_slice(&crc.to_be_bytes());
        let body = base32(&bytes);
        let mut out = String::from(CODE_PREFIX);
        for group in body.as_bytes().chunks(GROUP) {
            out.push('-');
            out.push_str(std::str::from_utf8(group).expect("ascii"));
        }
        out
    }

    /// Reads a pasted code. Spaces, line breaks and dashes are ignored, and
    /// so is letter case.
    pub fn parse(text: &str) -> Result<Self, JoinCodeError> {
        let compact: String = text
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .map(|c| c.to_ascii_uppercase())
            .collect();
        if compact.is_empty() {
            return Err(JoinCodeError::Empty);
        }
        let Some(rest) = compact.strip_prefix(PREFIX_LETTERS) else {
            return Err(JoinCodeError::NotACode);
        };
        // One digit of format version: the body may start with digits too,
        // and the dash after the version may have been lost in the paste.
        let Some(version) = rest.chars().next().and_then(|c| c.to_digit(10)) else {
            return Err(JoinCodeError::NotACode);
        };
        if version != VERSION {
            return Err(JoinCodeError::UnknownVersion(version));
        }
        let bytes = unbase32(&rest[1..])?;
        if bytes.len() < 1 + 2 + 4 {
            return Err(JoinCodeError::Damaged);
        }
        let (body, crc) = bytes.split_at(bytes.len() - 4);
        if checksum(body).to_be_bytes() != crc {
            return Err(JoinCodeError::Damaged);
        }
        let kind = body[0];
        let tag = u16::from_be_bytes([body[1], body[2]]);
        let route_len = match kind {
            KIND_UDP_V4 => 4 + 2,
            KIND_UDP_V6 => 16 + 2,
            other => return Err(JoinCodeError::UnsupportedRoute(other)),
        };
        if body.len() != 3 + SessionSecret::LEN + route_len {
            return Err(JoinCodeError::Damaged);
        }
        if tag != build_tag() {
            return Err(JoinCodeError::OtherBuild {
                code: tag,
                ours: build_tag(),
            });
        }
        let mut secret = [0u8; 16];
        secret.copy_from_slice(&body[3..19]);
        let route = &body[19..];
        let ip: IpAddr = match kind {
            KIND_UDP_V4 => Ipv4Addr::new(route[0], route[1], route[2], route[3]).into(),
            _ => {
                let mut octets = [0u8; 16];
                octets.copy_from_slice(&route[..16]);
                Ipv6Addr::from(octets).into()
            }
        };
        let port = u16::from_be_bytes([route[route.len() - 2], route[route.len() - 1]]);
        if port == 0 {
            return Err(JoinCodeError::Damaged);
        }
        Ok(JoinCode::udp(
            SocketAddr::new(ip, port),
            SessionSecret(secret),
        ))
    }
}

impl fmt::Display for JoinCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.encode())
    }
}

impl FromStr for JoinCode {
    type Err = JoinCodeError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

fn checksum(body: &[u8]) -> u32 {
    let mut hasher = crc32fast::Hasher::new();
    hasher.update(CODE_PREFIX.as_bytes());
    hasher.update(body);
    hasher.finalize()
}

fn base32(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 8 / 5 + 1);
    let (mut buffer, mut bits) = (0u32, 0u32);
    for &byte in bytes {
        buffer = (buffer << 8) | byte as u32;
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(ALPHABET[((buffer >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(ALPHABET[((buffer << (5 - bits)) & 31) as usize] as char);
    }
    out
}

fn symbol(c: char) -> Option<u32> {
    let c = match c {
        'I' | 'L' => '1',
        'O' => '0',
        other => other,
    };
    ALPHABET.iter().position(|&a| a as char == c).map(|i| i as u32)
}

fn unbase32(text: &str) -> Result<Vec<u8>, JoinCodeError> {
    let mut out = Vec::with_capacity(text.len() * 5 / 8);
    let (mut buffer, mut bits) = (0u32, 0u32);
    for c in text.chars() {
        let value = symbol(c).ok_or(JoinCodeError::BadCharacter(c))?;
        buffer = (buffer << 5) | value;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    // Padding bits must be zero, or a character was changed at the end.
    if bits >= 5 || buffer != 0 {
        return Err(JoinCodeError::Damaged);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code() -> JoinCode {
        JoinCode::udp(
            "81.2.69.160:7777".parse().unwrap(),
            SessionSecret::from_bytes([7; 16]),
        )
    }

    #[test]
    fn round_trips() {
        let code = code();
        let text = code.encode();
        assert!(text.starts_with("TP1-"));
        assert_eq!(JoinCode::parse(&text), Ok(code));
        assert_eq!(text.parse::<JoinCode>(), Ok(code));

        let v6 = JoinCode::udp(
            "[2a00:1450:4009::1]:40000".parse().unwrap(),
            SessionSecret::random(),
        );
        assert_eq!(JoinCode::parse(&v6.encode()), Ok(v6));

        let random = JoinCode::udp("192.168.1.20:7777".parse().unwrap(), SessionSecret::random());
        assert_eq!(JoinCode::parse(&random.to_string()), Ok(random));
    }

    #[test]
    fn short_enough_for_a_chat_message() {
        let text = code().encode();
        assert_eq!(text.chars().filter(|c| *c != '-').count(), 3 + 47);
        assert!(text.len() <= 60, "{text} is {} long", text.len());
        assert!(text.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
        for ambiguous in ['I', 'L', 'O', 'U'] {
            assert!(!text[3..].contains(ambiguous), "{text}");
        }
    }

    #[test]
    fn forgiving_about_case_spacing_and_lookalikes() {
        let text = code().encode();
        let sloppy = format!("  {}\n", text.to_lowercase().replace('-', " "));
        assert_eq!(JoinCode::parse(&sloppy), Ok(code()));
        let no_dashes = text.replace('-', "");
        assert_eq!(JoinCode::parse(&no_dashes), Ok(code()));
        // O for 0 and I or L for 1, as a person retyping might.
        let retyped: String = text
            .chars()
            .enumerate()
            .map(|(i, c)| match (i > 3, c) {
                (true, '0') => 'O',
                (true, '1') => 'l',
                (_, c) => c,
            })
            .collect();
        assert_eq!(JoinCode::parse(&retyped), Ok(code()));
    }

    #[test]
    fn every_single_character_change_is_caught() {
        let text = code().encode();
        for (i, c) in text.char_indices().skip(4) {
            if c == '-' {
                continue;
            }
            for replacement in ALPHABET.iter().map(|&b| b as char) {
                if replacement == c {
                    continue;
                }
                let mut mangled = text.clone();
                mangled.replace_range(i..i + 1, &replacement.to_string());
                assert!(JoinCode::parse(&mangled).is_err(), "{mangled} parsed");
            }
        }
    }

    #[test]
    fn mangled_pastes_say_why() {
        let text = code().encode();
        assert_eq!(JoinCode::parse(""), Err(JoinCodeError::Empty));
        assert_eq!(JoinCode::parse("   "), Err(JoinCodeError::Empty));
        assert_eq!(JoinCode::parse("192.168.1.20:7777"), Err(JoinCodeError::NotACode));
        assert_eq!(JoinCode::parse("TP-ABCDE"), Err(JoinCodeError::NotACode));
        assert_eq!(
            JoinCode::parse(&text.replacen("TP1", "TP2", 1)),
            Err(JoinCodeError::UnknownVersion(2))
        );
        assert_eq!(
            JoinCode::parse(&text[..text.len() - 6]),
            Err(JoinCodeError::Damaged),
            "cut short"
        );
        assert_eq!(
            JoinCode::parse(&format!("{text}A")),
            Err(JoinCodeError::Damaged),
            "extra character"
        );
        assert_eq!(
            JoinCode::parse(&format!("{}U{}", &text[..10], &text[11..])),
            Err(JoinCodeError::BadCharacter('U'))
        );
        let swapped = {
            let mut chars: Vec<char> = text.chars().collect();
            let (a, b) = (5, 6);
            assert_ne!(chars[a], chars[b], "pick two different characters");
            chars.swap(a, b);
            chars.into_iter().collect::<String>()
        };
        assert_eq!(JoinCode::parse(&swapped), Err(JoinCodeError::Damaged));
        for err in [
            JoinCodeError::Empty,
            JoinCodeError::NotACode,
            JoinCodeError::UnknownVersion(2),
            JoinCodeError::UnknownVersion(0),
            JoinCodeError::BadCharacter('U'),
            JoinCodeError::Damaged,
            JoinCodeError::OtherBuild { code: 1, ours: 2 },
            JoinCodeError::UnsupportedRoute(9),
        ] {
            assert!(err.message().ends_with('.'), "{err:?}");
        }
    }

    #[test]
    fn codes_from_another_build_are_refused_by_name() {
        let other = code().encode_tagged(build_tag() ^ 1);
        assert_eq!(
            JoinCode::parse(&other),
            Err(JoinCodeError::OtherBuild {
                code: build_tag() ^ 1,
                ours: build_tag()
            })
        );
    }

    #[test]
    fn unknown_route_kinds_are_refused() {
        let mut bytes = vec![9u8];
        bytes.extend_from_slice(&build_tag().to_be_bytes());
        bytes.extend_from_slice(&[0; 16]);
        bytes.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        let crc = checksum(&bytes);
        bytes.extend_from_slice(&crc.to_be_bytes());
        let text = format!("TP1{}", base32(&bytes));
        assert_eq!(JoinCode::parse(&text), Err(JoinCodeError::UnsupportedRoute(9)));
    }

    #[test]
    fn secrets_stay_out_of_debug_output() {
        let debug = format!("{:?}", code());
        assert!(debug.contains("81.2.69.160:7777"));
        assert!(!debug.contains("7, 7"));
        assert_eq!(format!("{:?}", SessionSecret::random()), "SessionSecret(hidden)");
    }

    #[test]
    fn keys_depend_on_the_secret() {
        let a = SessionSecret::from_bytes([1; 16]);
        let b = SessionSecret::from_bytes([2; 16]);
        assert_eq!(a.netcode_key(), a.netcode_key());
        assert_ne!(a.netcode_key(), b.netcode_key());
        assert_ne!(SessionSecret::random(), SessionSecret::random());
    }

    #[test]
    fn base32_round_trips_every_length() {
        for len in 0..40 {
            let bytes: Vec<u8> = (0..len).map(|i| (i * 37 + 11) as u8).collect();
            assert_eq!(unbase32(&base32(&bytes)).unwrap(), bytes);
        }
    }
}
