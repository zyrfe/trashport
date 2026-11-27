//! Just enough of the binary glTF container to read its JSON and to record
//! which inputs an export was made from.
//!
//! The pipeline writes its cache key into `asset.extras.assetpipe` of every
//! .glb. When the local cache is missing (a fresh clone, or a machine without
//! Blender) an export whose recorded key matches is still known to be current.

use serde_json::{Value, json};
use std::fs;
use std::io::{self, Read};
use std::path::Path;

const MAGIC: &[u8; 4] = b"glTF";
const CHUNK_JSON: u32 = 0x4E4F_534A;

fn invalid(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.into())
}

fn u32_at(bytes: &[u8], at: usize) -> io::Result<u32> {
    bytes
        .get(at..at + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| invalid("truncated .glb"))
}

/// Parses the JSON chunk of a .glb held in memory.
pub fn json_from_bytes(bytes: &[u8]) -> io::Result<Value> {
    let (json, _) = split(bytes)?;
    serde_json::from_slice(json).map_err(|e| invalid(format!("bad glTF JSON: {e}")))
}

/// Reads only the header and JSON chunk of a .glb on disk.
pub fn read_json(path: &Path) -> io::Result<Value> {
    let mut file = fs::File::open(path)?;
    let mut header = [0u8; 20];
    file.read_exact(&mut header)?;
    if &header[0..4] != MAGIC || u32_at(&header, 16)? != CHUNK_JSON {
        return Err(invalid("not a binary glTF file"));
    }
    let len = u32_at(&header, 12)? as usize;
    let mut json = vec![0u8; len];
    file.read_exact(&mut json)?;
    serde_json::from_slice(&json).map_err(|e| invalid(format!("bad glTF JSON: {e}")))
}

/// Returns (JSON chunk data, everything after the JSON chunk).
fn split(bytes: &[u8]) -> io::Result<(&[u8], &[u8])> {
    if bytes.len() < 20 || &bytes[0..4] != MAGIC {
        return Err(invalid("not a binary glTF file"));
    }
    if u32_at(bytes, 16)? != CHUNK_JSON {
        return Err(invalid("first glTF chunk is not JSON"));
    }
    let len = u32_at(bytes, 12)? as usize;
    let end = 20usize
        .checked_add(len)
        .filter(|e| *e <= bytes.len())
        .ok_or_else(|| invalid("truncated .glb"))?;
    Ok((&bytes[20..end], &bytes[end..]))
}

/// Rebuilds a .glb with new JSON, keeping the binary chunk byte for byte.
pub fn replace_json(bytes: &[u8], json: &Value) -> io::Result<Vec<u8>> {
    let (_, rest) = split(bytes)?;
    let mut text = serde_json::to_vec(json).map_err(io::Error::other)?;
    while !text.len().is_multiple_of(4) {
        text.push(b' ');
    }
    let total = 12 + 8 + text.len() + rest.len();
    let total = u32::try_from(total).map_err(|_| invalid("glTF too large"))?;
    let mut out = Vec::with_capacity(total as usize);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&total.to_le_bytes());
    out.extend_from_slice(&(text.len() as u32).to_le_bytes());
    out.extend_from_slice(&CHUNK_JSON.to_le_bytes());
    out.extend_from_slice(&text);
    out.extend_from_slice(rest);
    Ok(out)
}

/// Writes `key` into `asset.extras.assetpipe` of the .glb at `path`, in place.
pub fn record_key(path: &Path, key: &str) -> io::Result<()> {
    let bytes = fs::read(path)?;
    let mut json = json_from_bytes(&bytes)?;
    let asset = json
        .as_object_mut()
        .ok_or_else(|| invalid("glTF JSON is not an object"))?
        .entry("asset")
        .or_insert_with(|| json!({ "version": "2.0" }));
    let extras = asset
        .as_object_mut()
        .ok_or_else(|| invalid("glTF asset is not an object"))?
        .entry("extras")
        .or_insert_with(|| json!({}));
    if let Some(extras) = extras.as_object_mut() {
        extras.insert(
            "assetpipe".into(),
            json!({ "key": key, "pipeline": crate::cache::PIPELINE_VERSION }),
        );
    }
    let out = replace_json(&bytes, &json)?;
    fs::write(path, out)
}

/// The key recorded by [`record_key`], if any.
pub fn recorded_key(path: &Path) -> Option<String> {
    let json = read_json(path).ok()?;
    json.pointer("/asset/extras/assetpipe/key")?
        .as_str()
        .map(str::to_owned)
}

/// Names of the animations in a glTF JSON document.
pub fn animation_names(json: &Value) -> Vec<String> {
    json.get("animations")
        .and_then(Value::as_array)
        .map(|anims| {
            anims
                .iter()
                .filter_map(|a| a.get("name")?.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    /// A minimal valid .glb with one buffer.
    fn sample() -> Vec<u8> {
        let json = json!({
            "asset": { "version": "2.0", "generator": "test" },
            "animations": [ { "name": "Idle" }, { "name": "Walk" } ],
            "buffers": [ { "byteLength": 8 } ]
        });
        let mut text = serde_json::to_vec(&json).unwrap();
        while !text.len().is_multiple_of(4) {
            text.push(b' ');
        }
        let bin = [1u8, 2, 3, 4, 5, 6, 7, 8];
        let total = 12 + 8 + text.len() + 8 + bin.len();
        let mut out = Vec::new();
        out.extend_from_slice(b"glTF");
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&(text.len() as u32).to_le_bytes());
        out.extend_from_slice(&CHUNK_JSON.to_le_bytes());
        out.extend_from_slice(&text);
        out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        out.extend_from_slice(&0x004E_4942u32.to_le_bytes());
        out.extend_from_slice(&bin);
        out
    }

    #[test]
    fn reads_animation_names() {
        let json = json_from_bytes(&sample()).unwrap();
        assert_eq!(animation_names(&json), ["Idle", "Walk"]);
    }

    #[test]
    fn records_key_and_keeps_binary_chunk() {
        let tmp = TempDir::new("glb");
        let path = tmp.path().join("a.glb");
        fs::write(&path, sample()).unwrap();
        assert_eq!(recorded_key(&path), None);
        record_key(&path, "abc123").unwrap();
        assert_eq!(recorded_key(&path).as_deref(), Some("abc123"));

        let bytes = fs::read(&path).unwrap();
        assert_eq!(
            u32_at(&bytes, 8).unwrap() as usize,
            bytes.len(),
            "header length"
        );
        let json_len = u32_at(&bytes, 12).unwrap() as usize;
        assert_eq!(json_len % 4, 0, "JSON chunk is padded");
        assert!(
            bytes.ends_with(&[1, 2, 3, 4, 5, 6, 7, 8]),
            "binary chunk untouched"
        );
        let json = read_json(&path).unwrap();
        assert_eq!(json["asset"]["generator"], "test");
        assert_eq!(animation_names(&json), ["Idle", "Walk"]);

        // Recording again replaces the key.
        record_key(&path, "def456").unwrap();
        assert_eq!(recorded_key(&path).as_deref(), Some("def456"));
    }

    #[test]
    fn rejects_garbage() {
        assert!(json_from_bytes(b"not a glb at all, really").is_err());
        let mut truncated = sample();
        truncated.truncate(30);
        assert!(json_from_bytes(&truncated).is_err());
    }
}
