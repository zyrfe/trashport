//! The save file: a header anyone can read without the game's data, then a
//! compressed body of named, versioned sections.
//!
//! ```text
//! "TRASHSAV"           8 bytes of magic
//! format version       u32, little-endian
//! header length        u32
//! header               MessagePack (named fields): Header
//! body length          u64
//! body checksum        u32, CRC-32 of the compressed body
//! body                 zlib-compressed sections, one after another:
//!     name length u16, name (UTF-8), version u32, length u32, data
//! ```
//!
//! Section data is MessagePack with named fields and variants, so a section
//! can grow fields (with `#[serde(default)]`) without a version bump, and a
//! section the game does not know is skipped by its length.

use std::fmt;
use std::io::{Read, Write};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::content::ContentIds;

/// The first bytes of every save file.
pub const MAGIC: &[u8; 8] = b"TRASHSAV";
/// The layout of the file around the sections. Bump it only when the frame
/// itself changes; sections carry their own versions.
pub const FORMAT_VERSION: u32 = 1;
/// The game's version, written into every save.
pub const GAME_VERSION: &str = env!("CARGO_PKG_VERSION");
/// File name extension of save files.
pub const EXTENSION: &str = "tsav";

/// Longest header accepted, so a corrupt length does not allocate gigabytes.
const MAX_HEADER: u32 = 16 << 20;
/// Largest body accepted.
const MAX_BODY: u64 = 4 << 30;

/// What a save is of, readable without loading it: for slot lists, the
/// metadata file and the fallback to older saves.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SaveInfo {
    /// The slot's name when it was saved.
    pub slot: String,
    /// Scenario id the game started from, if any.
    pub scenario: Option<String>,
    /// Scenario display name.
    pub scenario_name: Option<String>,
    /// Map id.
    pub map: String,
    /// The seed the game's luck was mixed with; 0 for the usual game.
    pub seed: u64,
    pub tick: u64,
    /// Game day, from 1.
    pub day: u64,
    /// Time of day, "14:05".
    pub time: String,
    /// Port class display name.
    pub port_class: String,
    pub class_rank: u8,
    /// Wallet balance in hundredths of a credit.
    pub wallet: i64,
    /// Real seconds the game has been played, over every session.
    pub played_secs: u64,
    /// When the save was written, in seconds since the Unix epoch.
    pub saved_at: u64,
    /// Why it was written: "Manual", "Autosave", "NewDay", "Shutdown".
    pub reason: String,
    /// Landing pads and rooms, for the summary.
    pub pads: u32,
    pub rooms: u32,
    /// One line: "Truck Stop · Day 12 · 3 pads · 7 rooms".
    pub summary: String,
}

/// The header of a save file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Header {
    pub game_version: String,
    pub info: SaveInfo,
    /// The ids of the data the save was made against.
    pub content: ContentIds,
    /// Save ids handed out: entity `n` of the loaded world is id `n`.
    pub entities: u64,
    /// The section names and versions in the body, in order.
    pub sections: Vec<(String, u32)>,
}

/// One section as stored.
#[derive(Clone, Debug, PartialEq)]
pub struct RawSection {
    pub name: String,
    pub version: u32,
    pub data: Vec<u8>,
}

/// A save file read into memory, sections still encoded.
#[derive(Clone, Debug, PartialEq)]
pub struct SaveFile {
    pub header: Header,
    pub sections: Vec<RawSection>,
}

impl SaveFile {
    pub fn section(&self, name: &str) -> Option<&RawSection> {
        self.sections.iter().find(|s| s.name == name)
    }
}

/// Why a save could not be written or read.
#[derive(Clone, Debug, PartialEq)]
pub enum SaveError {
    /// Reading or writing the disk failed.
    Io(String),
    /// Not a save file at all.
    NotASave,
    /// Made by a newer game whose file layout this one cannot read.
    NewerFormat { found: u32, supported: u32 },
    /// The file is damaged: cut short, or its contents do not check out.
    Corrupt(String),
    /// Made against different game data, and it would be misread.
    Content(Vec<String>),
    /// A section made by a newer version of its crate.
    NewerSection {
        name: String,
        found: u32,
        supported: u32,
    },
    /// A section could not be written or restored.
    Section { name: String, reason: String },
    /// A slot problem: no such slot, a duplicate name and the like.
    Slot(String),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SaveError::Io(err) => write!(f, "{err}"),
            SaveError::NotASave => write!(f, "not a Trashport save file"),
            SaveError::NewerFormat { found, supported } => write!(
                f,
                "made by a newer version of the game (file format {found}; this game reads up to {supported})"
            ),
            SaveError::Corrupt(why) => write!(f, "the save is damaged: {why}"),
            SaveError::Content(problems) => write!(
                f,
                "the save was made with different game data: {}",
                problems.join("; ")
            ),
            SaveError::NewerSection {
                name,
                found,
                supported,
            } => write!(
                f,
                "section `{name}` was saved by a newer version of the game (version {found}; this game reads up to {supported})"
            ),
            SaveError::Section { name, reason } => write!(f, "section `{name}`: {reason}"),
            SaveError::Slot(why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for SaveError {}

impl From<std::io::Error> for SaveError {
    fn from(err: std::io::Error) -> Self {
        SaveError::Io(err.to_string())
    }
}

/// Encodes a value as section data: MessagePack with named fields.
pub fn encode<T: Serialize + ?Sized>(value: &T) -> Result<Vec<u8>, String> {
    rmp_serde::to_vec_named(value).map_err(|err| err.to_string())
}

/// Decodes section data. Entities are mapped to the loading world's when a
/// load is in progress on this thread.
pub fn decode<T: DeserializeOwned>(data: &[u8]) -> Result<T, String> {
    rmp_serde::from_slice(data).map_err(|err| err.to_string())
}

/// Section data as readable text, without knowing its type: RON, with the
/// field names the data carries. Entities show as their save ids.
pub fn dump(data: &[u8]) -> Result<String, String> {
    let value: ron::Value = rmp_serde::from_slice(data).map_err(|err| err.to_string())?;
    ron::ser::to_string_pretty(
        &value,
        ron::ser::PrettyConfig::default().struct_names(false),
    )
    .map_err(|err| err.to_string())
}

/// How hard the body is compressed. Measured on a 512 by 512 port with 300
/// rooms (31 MB of sections): level 6 writes 2.1 MB, level 1 2.7 MB, in the
/// same time, which encoding the sections dominates. Saves are about a
/// tenth of their sections' size.
const COMPRESSION: u32 = 6;

/// Writes a whole save file.
pub fn write_file(header: &Header, sections: &[RawSection]) -> Result<Vec<u8>, SaveError> {
    let mut body = Vec::new();
    for section in sections {
        let name = section.name.as_bytes();
        let len = u16::try_from(name.len()).map_err(|_| SaveError::Section {
            name: section.name.clone(),
            reason: "name too long".into(),
        })?;
        let data_len = u32::try_from(section.data.len()).map_err(|_| SaveError::Section {
            name: section.name.clone(),
            reason: "more than 4 GB".into(),
        })?;
        body.extend_from_slice(&len.to_le_bytes());
        body.extend_from_slice(name);
        body.extend_from_slice(&section.version.to_le_bytes());
        body.extend_from_slice(&data_len.to_le_bytes());
        body.extend_from_slice(&section.data);
    }
    let mut encoder = flate2::write::ZlibEncoder::new(
        Vec::with_capacity(body.len() / 4),
        flate2::Compression::new(COMPRESSION),
    );
    encoder.write_all(&body)?;
    let compressed = encoder.finish()?;

    let header = encode(header).map_err(|reason| SaveError::Section {
        name: "header".into(),
        reason,
    })?;
    let mut file = Vec::with_capacity(compressed.len() + header.len() + 32);
    file.extend_from_slice(MAGIC);
    file.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
    file.extend_from_slice(&(header.len() as u32).to_le_bytes());
    file.extend_from_slice(&header);
    file.extend_from_slice(&(compressed.len() as u64).to_le_bytes());
    file.extend_from_slice(&crc32fast::hash(&compressed).to_le_bytes());
    file.extend_from_slice(&compressed);
    Ok(file)
}

/// A cursor over file bytes that reports a short file as corruption.
struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize, what: &str) -> Result<&'a [u8], SaveError> {
        let end = self
            .at
            .checked_add(n)
            .filter(|end| *end <= self.bytes.len());
        let Some(end) = end else {
            return Err(SaveError::Corrupt(format!(
                "the file ends in the middle of the {what} (cut short at {} bytes)",
                self.bytes.len()
            )));
        };
        let slice = &self.bytes[self.at..end];
        self.at = end;
        Ok(slice)
    }

    fn u16(&mut self, what: &str) -> Result<u16, SaveError> {
        Ok(u16::from_le_bytes(self.take(2, what)?.try_into().unwrap()))
    }

    fn u32(&mut self, what: &str) -> Result<u32, SaveError> {
        Ok(u32::from_le_bytes(self.take(4, what)?.try_into().unwrap()))
    }

    fn u64(&mut self, what: &str) -> Result<u64, SaveError> {
        Ok(u64::from_le_bytes(self.take(8, what)?.try_into().unwrap()))
    }
}

/// Reads the magic, the format version and the header, from the first part
/// of a file (all of it, or enough to hold the header).
pub fn read_header(bytes: &[u8]) -> Result<Header, SaveError> {
    let mut cursor = Cursor { bytes, at: 0 };
    read_header_from(&mut cursor)
}

fn read_header_from(cursor: &mut Cursor) -> Result<Header, SaveError> {
    if cursor.bytes.len() < MAGIC.len() || &cursor.bytes[..MAGIC.len()] != MAGIC {
        return Err(SaveError::NotASave);
    }
    cursor.take(MAGIC.len(), "magic")?;
    let version = cursor.u32("format version")?;
    if version > FORMAT_VERSION {
        return Err(SaveError::NewerFormat {
            found: version,
            supported: FORMAT_VERSION,
        });
    }
    if version == 0 {
        return Err(SaveError::Corrupt("format version 0".into()));
    }
    let len = cursor.u32("header length")?;
    if len > MAX_HEADER {
        return Err(SaveError::Corrupt(format!("a header of {len} bytes")));
    }
    let header = cursor.take(len as usize, "header")?;
    decode(header).map_err(|err| SaveError::Corrupt(format!("the header does not read: {err}")))
}

/// Reads a whole save file, checking it and splitting its sections.
pub fn read_file(bytes: &[u8]) -> Result<SaveFile, SaveError> {
    let mut cursor = Cursor { bytes, at: 0 };
    let header = read_header_from(&mut cursor)?;
    let len = cursor.u64("body length")?;
    if len > MAX_BODY {
        return Err(SaveError::Corrupt(format!("a body of {len} bytes")));
    }
    let checksum = cursor.u32("body checksum")?;
    let compressed = cursor.take(len as usize, "body")?;
    if crc32fast::hash(compressed) != checksum {
        return Err(SaveError::Corrupt("the checksum does not match".into()));
    }
    if cursor.at != bytes.len() {
        return Err(SaveError::Corrupt(format!(
            "{} stray bytes after the body",
            bytes.len() - cursor.at
        )));
    }
    let mut body = Vec::new();
    flate2::read::ZlibDecoder::new(compressed)
        .read_to_end(&mut body)
        .map_err(|err| SaveError::Corrupt(format!("the body does not decompress: {err}")))?;
    let mut cursor = Cursor {
        bytes: &body,
        at: 0,
    };
    let mut sections = Vec::new();
    while cursor.at < body.len() {
        let name_len = cursor.u16("section name")?;
        let name = cursor.take(name_len as usize, "section name")?;
        let name = String::from_utf8(name.to_vec())
            .map_err(|_| SaveError::Corrupt("a section name is not text".into()))?;
        let version = cursor.u32("section version")?;
        let len = cursor.u32("section length")?;
        let data = cursor.take(len as usize, "section data")?.to_vec();
        sections.push(RawSection {
            name,
            version,
            data,
        });
    }
    Ok(SaveFile { header, sections })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> (Header, Vec<RawSection>) {
        let header = Header {
            game_version: GAME_VERSION.into(),
            info: SaveInfo {
                slot: "Test".into(),
                day: 3,
                ..Default::default()
            },
            entities: 2,
            sections: vec![("a".into(), 1), ("b".into(), 4)],
            ..Default::default()
        };
        let sections = vec![
            RawSection {
                name: "a".into(),
                version: 1,
                data: encode(&(1u32, "one")).unwrap(),
            },
            RawSection {
                name: "b".into(),
                version: 4,
                data: vec![0; 10_000],
            },
        ];
        (header, sections)
    }

    #[test]
    fn a_file_round_trips() {
        let (header, sections) = sample();
        let bytes = write_file(&header, &sections).unwrap();
        assert!(
            bytes.len() < 1000,
            "the zeros compress: {} bytes",
            bytes.len()
        );
        assert_eq!(read_header(&bytes).unwrap(), header);
        let file = read_file(&bytes).unwrap();
        assert_eq!(file.header, header);
        assert_eq!(file.sections, sections);
        let (n, s): (u32, String) = decode(&file.section("a").unwrap().data).unwrap();
        assert_eq!((n, s.as_str()), (1, "one"));
    }

    #[test]
    fn damage_is_refused_with_a_reason() {
        let (header, sections) = sample();
        let bytes = write_file(&header, &sections).unwrap();
        // Cut short anywhere.
        for len in [0, 5, 12, 20, bytes.len() / 2, bytes.len() - 1] {
            let err = read_file(&bytes[..len]).unwrap_err();
            assert!(
                matches!(err, SaveError::Corrupt(_) | SaveError::NotASave),
                "{len}: {err}"
            );
        }
        // A flipped byte in the body.
        let mut flipped = bytes.clone();
        let last = flipped.len() - 3;
        flipped[last] ^= 0x40;
        assert_eq!(
            read_file(&flipped).unwrap_err(),
            SaveError::Corrupt("the checksum does not match".into())
        );
        // Not a save.
        assert_eq!(
            read_file(b"hello world, a text file").unwrap_err(),
            SaveError::NotASave
        );
        // A newer layout.
        let mut newer = bytes.clone();
        newer[8..12].copy_from_slice(&(FORMAT_VERSION + 1).to_le_bytes());
        let err = read_file(&newer).unwrap_err();
        assert_eq!(
            err,
            SaveError::NewerFormat {
                found: FORMAT_VERSION + 1,
                supported: FORMAT_VERSION
            }
        );
        assert!(err.to_string().contains("newer version"), "{err}");
    }

    #[test]
    fn sections_dump_as_text() {
        #[derive(Serialize)]
        struct Thing {
            name: &'static str,
            count: u32,
            kind: Kind,
        }
        #[derive(Serialize)]
        enum Kind {
            Big { size: u8 },
        }
        let data = encode(&Thing {
            name: "pump",
            count: 3,
            kind: Kind::Big { size: 9 },
        })
        .unwrap();
        let text = dump(&data).unwrap();
        assert!(text.contains("\"name\": \"pump\""), "{text}");
        assert!(text.contains("\"Big\""), "{text}");
    }
}
