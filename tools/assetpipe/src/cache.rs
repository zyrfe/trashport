//! Content hashing and the per-asset record of the last export.
//!
//! An asset is up to date when the hash of its .blend, the files it pulls in
//! (linked libraries, unpacked images), the export script and the pipeline
//! version all match the last successful export. Hashing is memoised on file
//! size and modification time, so a no-op run reads only file metadata.

use crate::meta::Meta;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// Bump when a change to the Rust side alters what gets written, so every
/// asset is exported again.
pub const PIPELINE_VERSION: u32 = 1;

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

pub fn hash_file(path: &Path) -> io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex(&hasher.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Hash of the export script, ignoring line-ending differences so a Windows
/// checkout with CRLF endings agrees with everyone else.
pub fn script_hash(script: &str) -> String {
    sha256_hex(script.replace("\r\n", "\n").as_bytes())
}

/// A file's content hash and the metadata it was computed from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    /// How the file is named in the key: relative to the assets directory
    /// when it is inside it, so keys match across machines.
    pub name: String,
    pub size: u64,
    /// Modification time as (seconds, nanoseconds) since the Unix epoch.
    pub mtime: (u64, u32),
    /// SHA-256 of the contents, or "missing".
    pub hash: String,
}

pub const MISSING: &str = "missing";

fn file_meta(path: &Path) -> io::Result<(u64, (u64, u32))> {
    let md = fs::metadata(path)?;
    let mtime = md
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| (d.as_secs(), d.subsec_nanos()))
        .unwrap_or((0, 0));
    Ok((md.len(), mtime))
}

/// Stamps `path`, reusing `previous.hash` when size and mtime are unchanged.
pub fn stamp(path: &Path, name: String, previous: Option<&Stamp>) -> io::Result<Stamp> {
    let (size, mtime) = file_meta(path)?;
    if let Some(prev) = previous
        && prev.size == size
        && prev.mtime == mtime
        && prev.hash != MISSING
        && mtime != (0, 0)
    {
        return Ok(Stamp {
            name,
            size,
            mtime,
            hash: prev.hash.clone(),
        });
    }
    Ok(Stamp {
        name,
        size,
        mtime,
        hash: hash_file(path)?,
    })
}

/// Like [`stamp`] but a missing file is recorded rather than an error.
pub fn stamp_dependency(path: &Path, name: String, previous: Option<&Stamp>) -> Stamp {
    stamp(path, name.clone(), previous).unwrap_or(Stamp {
        name,
        size: 0,
        mtime: (0, 0),
        hash: MISSING.into(),
    })
}

/// True when the file still has the size and mtime it had when stamped.
pub fn unchanged_since(path: &Path, stamp: &Stamp) -> bool {
    file_meta(path).is_ok_and(|(size, mtime)| size == stamp.size && mtime == stamp.mtime)
}

/// Everything that decides an asset's export, folded into one hash.
pub fn compute_key(script_hash: &str, asset: &str, blend: &Stamp, deps: &[Stamp]) -> String {
    let mut text = format!(
        "trashport-assetpipe\npipeline {PIPELINE_VERSION}\nscript {script_hash}\nasset {asset}\nblend {}\n",
        blend.hash
    );
    let mut deps: Vec<&Stamp> = deps.iter().collect();
    deps.sort_by(|a, b| a.name.cmp(&b.name));
    for dep in deps {
        text.push_str(&format!("dep {} {}\n", dep.name, dep.hash));
    }
    sha256_hex(text.as_bytes())
}

/// The result of the last attempt at an asset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Outcome {
    Exported {
        meta: Meta,
    },
    /// The export script rejected the file. Not retried until something in
    /// the key changes, so a broken file does not relaunch Blender every build.
    Failed {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub pipeline: u32,
    pub key: String,
    pub blend: Stamp,
    pub deps: Vec<Stamp>,
    pub outcome: Outcome,
    pub warnings: Vec<String>,
    /// The key the current icon was rendered from, if any.
    #[serde(default)]
    pub icon_key: Option<String>,
}

/// What to do with an asset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    UpToDate,
    /// Unchanged since an attempt that failed for a reason in the file itself.
    KnownFailure(String),
    Export,
}

/// Decides from the cache entry, the current key, and whether the .glb exists.
pub fn decide(entry: Option<&Entry>, key: &str, glb_exists: bool, force: bool) -> Decision {
    let Some(entry) = entry else {
        return Decision::Export;
    };
    if force || entry.pipeline != PIPELINE_VERSION || entry.key != key {
        return Decision::Export;
    }
    match &entry.outcome {
        Outcome::Exported { .. } if glb_exists => Decision::UpToDate,
        Outcome::Exported { .. } => Decision::Export,
        Outcome::Failed { reason } => Decision::KnownFailure(reason.clone()),
    }
}

/// Per-asset cache files under `assets/.assetpipe-cache/entries/`.
pub struct Cache {
    dir: PathBuf,
}

impl Cache {
    pub fn new(cache_dir: &Path) -> Self {
        Cache {
            dir: cache_dir.join("entries"),
        }
    }

    pub fn path(&self, category: &str, id: &str) -> PathBuf {
        self.dir.join(category).join(format!("{id}.json"))
    }

    /// The entry for an asset. A missing or unreadable entry is `None`.
    pub fn load(&self, category: &str, id: &str) -> Option<Entry> {
        let text = fs::read_to_string(self.path(category, id)).ok()?;
        serde_json::from_str(&text).ok()
    }

    pub fn save(&self, category: &str, id: &str, entry: &Entry) -> io::Result<()> {
        let text = serde_json::to_string_pretty(entry).map_err(io::Error::other)?;
        crate::write_atomic(&self.path(category, id), text.as_bytes())
    }

    pub fn remove(&self, category: &str, id: &str) {
        let _ = fs::remove_file(self.path(category, id));
    }

    /// Entries whose asset is not in `live`, as (category, id).
    pub fn stale_entries(&self, live: &[(String, String)]) -> Vec<(String, String)> {
        let mut stale = Vec::new();
        let Ok(categories) = fs::read_dir(&self.dir) else {
            return stale;
        };
        for category in categories.flatten() {
            let Some(cat) = category.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let Ok(files) = fs::read_dir(category.path()) else {
                continue;
            };
            for file in files.flatten() {
                let name = file.file_name();
                let Some(id) = name.to_str().and_then(|n| n.strip_suffix(".json")) else {
                    continue;
                };
                if !live.iter().any(|(c, i)| *c == cat && i == id) {
                    stale.push((cat.clone(), id.to_owned()));
                }
            }
        }
        stale.sort();
        stale
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::Bounds;
    use crate::testutil::TempDir;
    use std::collections::BTreeMap;

    fn meta() -> Meta {
        Meta {
            id: "crate".into(),
            category: "props".into(),
            bounds: Bounds {
                min: [0.0; 3],
                max: [1.0; 3],
            },
            sockets: BTreeMap::new(),
            animations: vec![],
            triangles: 12,
        }
    }

    fn blend_stamp(hash: &str) -> Stamp {
        Stamp {
            name: "blend/props/crate.blend".into(),
            size: 10,
            mtime: (1, 2),
            hash: hash.into(),
        }
    }

    fn entry(key: &str, outcome: Outcome) -> Entry {
        Entry {
            pipeline: PIPELINE_VERSION,
            key: key.into(),
            blend: blend_stamp("b"),
            deps: vec![],
            outcome,
            warnings: vec![],
            icon_key: None,
        }
    }

    #[test]
    fn sha256_known_vectors() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let tmp = TempDir::new("hash");
        let path = tmp.path().join("f");
        // Bigger than one read buffer, to cover streaming.
        let data: Vec<u8> = (0..(3 << 20) + 17).map(|i| (i % 251) as u8).collect();
        fs::write(&path, &data).unwrap();
        assert_eq!(hash_file(&path).unwrap(), sha256_hex(&data));
    }

    #[test]
    fn script_hash_ignores_line_endings() {
        assert_eq!(script_hash("a\r\nb\r\n"), script_hash("a\nb\n"));
        assert_ne!(script_hash("a\nb\n"), script_hash("a\nc\n"));
    }

    #[test]
    fn key_depends_on_every_input() {
        let blend = blend_stamp("aaaa");
        let dep = Stamp {
            name: "textures/wood.png".into(),
            size: 1,
            mtime: (0, 0),
            hash: "dddd".into(),
        };
        let base = compute_key("s1", "props/crate", &blend, std::slice::from_ref(&dep));
        assert_eq!(
            base,
            compute_key("s1", "props/crate", &blend, std::slice::from_ref(&dep))
        );
        assert_ne!(
            base,
            compute_key("s2", "props/crate", &blend, std::slice::from_ref(&dep))
        );
        assert_ne!(
            base,
            compute_key("s1", "props/barrel", &blend, std::slice::from_ref(&dep))
        );
        assert_ne!(
            base,
            compute_key(
                "s1",
                "props/crate",
                &blend_stamp("bbbb"),
                std::slice::from_ref(&dep)
            )
        );
        assert_ne!(base, compute_key("s1", "props/crate", &blend, &[]));
        let changed = Stamp {
            hash: "eeee".into(),
            ..dep.clone()
        };
        assert_ne!(base, compute_key("s1", "props/crate", &blend, &[changed]));
        // Size and mtime are only a memo; they do not change the key.
        let touched = Stamp {
            mtime: (99, 0),
            size: 5,
            ..blend.clone()
        };
        assert_eq!(
            base,
            compute_key("s1", "props/crate", &touched, std::slice::from_ref(&dep))
        );
        // Dependency order does not matter.
        let other = Stamp {
            name: "a.png".into(),
            ..dep.clone()
        };
        assert_eq!(
            compute_key("s1", "x/y", &blend, &[dep.clone(), other.clone()]),
            compute_key("s1", "x/y", &blend, &[other, dep])
        );
    }

    #[test]
    fn decisions() {
        let ok = entry("k", Outcome::Exported { meta: meta() });
        let bad = entry(
            "k",
            Outcome::Failed {
                reason: "no `Export` collection".into(),
            },
        );
        assert_eq!(decide(None, "k", true, false), Decision::Export);
        assert_eq!(decide(Some(&ok), "k", true, false), Decision::UpToDate);
        assert_eq!(
            decide(Some(&ok), "k", false, false),
            Decision::Export,
            "deleted output"
        );
        assert_eq!(
            decide(Some(&ok), "other", true, false),
            Decision::Export,
            "changed input"
        );
        assert_eq!(
            decide(Some(&ok), "k", true, true),
            Decision::Export,
            "--force"
        );
        let old = Entry {
            pipeline: PIPELINE_VERSION + 1,
            ..ok.clone()
        };
        assert_eq!(
            decide(Some(&old), "k", true, false),
            Decision::Export,
            "other pipeline version"
        );
        assert_eq!(
            decide(Some(&bad), "k", false, false),
            Decision::KnownFailure("no `Export` collection".into())
        );
        assert_eq!(
            decide(Some(&bad), "k2", false, false),
            Decision::Export,
            "fixed file is retried"
        );
        assert_eq!(
            decide(Some(&bad), "k", false, true),
            Decision::Export,
            "--force retries failures"
        );
    }

    #[test]
    fn stamps_are_memoised_on_size_and_mtime() {
        let tmp = TempDir::new("stamp");
        let path = tmp.path().join("a.blend");
        fs::write(&path, b"one").unwrap();
        let first = stamp(&path, "a".into(), None).unwrap();
        assert_eq!(first.hash, sha256_hex(b"one"));
        // Same metadata: the stored hash is trusted without reading the file.
        let fake = Stamp {
            hash: "memo".into(),
            ..first.clone()
        };
        assert_eq!(stamp(&path, "a".into(), Some(&fake)).unwrap().hash, "memo");
        assert!(unchanged_since(&path, &first));
        // Different size: rehashed.
        fs::write(&path, b"three").unwrap();
        let second = stamp(&path, "a".into(), Some(&fake)).unwrap();
        assert_eq!(second.hash, sha256_hex(b"three"));
        assert!(!unchanged_since(&path, &first));
        // Missing dependencies are recorded, not errors.
        let gone = stamp_dependency(&tmp.path().join("nope.png"), "nope.png".into(), None);
        assert_eq!(gone.hash, MISSING);
    }

    #[test]
    fn entries_round_trip_on_disk() {
        let tmp = TempDir::new("entries");
        let cache = Cache::new(tmp.path());
        assert!(cache.load("props", "crate").is_none());
        let e = entry("k", Outcome::Exported { meta: meta() });
        cache.save("props", "crate", &e).unwrap();
        assert_eq!(cache.load("props", "crate"), Some(e.clone()));
        let f = entry(
            "k",
            Outcome::Failed {
                reason: "nope".into(),
            },
        );
        cache.save("ships", "tug", &f).unwrap();
        assert_eq!(cache.load("ships", "tug"), Some(f));
        let live = vec![("props".to_string(), "crate".to_string())];
        assert_eq!(
            cache.stale_entries(&live),
            vec![("ships".to_string(), "tug".to_string())]
        );
        // A corrupt entry is treated as absent.
        fs::write(cache.path("props", "crate"), b"{ not json").unwrap();
        assert!(cache.load("props", "crate").is_none());
    }
}
