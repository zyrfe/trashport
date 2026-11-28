//! Save slots on disk, usable without a running game: for menus, tools
//! and tests.
//!
//! A slot is a folder under the saves root, named by an id derived from the
//! name the player chose. In it:
//!
//! ```text
//! slot.ron        what the slot is: name, scenario, map, seed, day, wallet...
//! current.tsav    the latest save
//! auto-1.tsav     the last three autosaves (new day, interval, on exit),
//! auto-2.tsav     newest first
//! auto-3.tsav
//! manual.tsav     the last save a player asked for
//! ```
//!
//! `current.tsav` is the same file as `auto-1` or `manual` (a hard link, or
//! a copy where links are not available). Every file is written to a
//! temporary file in the slot, flushed to disk, then renamed over the old
//! one, so a crash mid-write leaves the previous save in place.
//!
//! The root is the platform's data folder (`~/Library/Application
//! Support/Trashport/saves` on macOS, `%APPDATA%\Trashport\saves` on
//! Windows, `~/.local/share/Trashport/saves` on Linux), or the folder in
//! the `TRASHPORT_SAVES` environment variable.

use std::fmt;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use protocol::save::SaveReason;
use serde::{Deserialize, Serialize};

use crate::format::{self, EXTENSION, FORMAT_VERSION, GAME_VERSION, Header, SaveError, SaveInfo};

/// The environment variable that moves the saves root.
pub const SAVES_ENV: &str = "TRASHPORT_SAVES";
/// The metadata file in every slot.
pub const META_FILE: &str = "slot.ron";
/// Longest slot name.
pub const MAX_NAME: usize = 64;
/// Longest slot id (folder name).
const MAX_ID: usize = 48;
/// Autosaves kept besides the current save.
pub const AUTOSAVES: usize = 3;

/// Seconds since the Unix epoch.
pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

// ---------------------------------------------------------------------------
// The root

/// The folder that holds every slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavesRoot(pub PathBuf);

impl SavesRoot {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self(path.into())
    }

    /// `TRASHPORT_SAVES` if set, else the platform's data folder for
    /// Trashport, else `saves` in the working folder.
    pub fn from_env() -> Self {
        if let Some(path) = std::env::var_os(SAVES_ENV).filter(|p| !p.is_empty()) {
            return Self(PathBuf::from(path));
        }
        Self::platform()
    }

    /// The platform's data folder for Trashport, ignoring the environment.
    pub fn platform() -> Self {
        match dirs_next::data_dir() {
            Some(dir) => Self(dir.join("Trashport").join("saves")),
            None => Self(PathBuf::from("saves")),
        }
    }

    /// `path` when given, else [`SavesRoot::from_env`].
    pub fn or_default(path: Option<PathBuf>) -> Self {
        path.map_or_else(Self::from_env, Self)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// The folder of slot `id`.
    pub fn slot_dir(&self, id: &SlotId) -> PathBuf {
        self.0.join(&id.0)
    }
}

impl fmt::Display for SavesRoot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0.display())
    }
}

// ---------------------------------------------------------------------------
// Names and ids

/// A slot's folder name: lower-case letters, digits and dashes, derived
/// from its name with [`SlotId::from_name`].
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SlotId(pub String);

impl fmt::Display for SlotId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

const RESERVED: &[&str] = &[
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

impl SlotId {
    /// The id for a slot name: "Promenade, day 5!" is `promenade-day-5`.
    /// Letters with accents lose them where that is simple; anything else
    /// becomes a dash. Fails for a name with no letters or digits at all.
    pub fn from_name(name: &str) -> Result<Self, SaveError> {
        let name = check_name(name)?;
        let mut id = String::new();
        let mut dash = false;
        for c in name.chars().flat_map(fold) {
            if c.is_ascii_alphanumeric() {
                if dash && !id.is_empty() {
                    id.push('-');
                }
                dash = false;
                id.push(c.to_ascii_lowercase());
            } else {
                dash = true;
            }
            if id.len() >= MAX_ID {
                break;
            }
        }
        let id = id.trim_end_matches('-').to_owned();
        if id.is_empty() {
            return Err(SaveError::Slot(format!(
                "“{name}” cannot name a slot: use some letters or digits"
            )));
        }
        if RESERVED.contains(&id.as_str()) {
            return Ok(Self(format!("{id}-slot")));
        }
        Ok(Self(id))
    }

    /// An id read from a folder name, if it is one this game could have made.
    pub fn parse(id: &str) -> Option<Self> {
        let valid = !id.is_empty()
            && id.len() <= MAX_ID + 5
            && id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            && !id.starts_with('-');
        valid.then(|| Self(id.to_owned()))
    }
}

/// Accented Latin letters to plain ones, so "Café" is `cafe`.
fn fold(c: char) -> impl Iterator<Item = char> {
    let plain = match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' => 'a',
        'ç' | 'Ç' => 'c',
        'è' | 'é' | 'ê' | 'ë' | 'È' | 'É' | 'Ê' | 'Ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' | 'Ì' | 'Í' | 'Î' | 'Ï' => 'i',
        'ñ' | 'Ñ' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' | 'Ø' => 'o',
        'ù' | 'ú' | 'û' | 'ü' | 'Ù' | 'Ú' | 'Û' | 'Ü' => 'u',
        'ý' | 'ÿ' | 'Ý' => 'y',
        'ß' => 's',
        c => c,
    };
    std::iter::once(plain)
}

/// A slot name, trimmed, or why it cannot be one.
pub fn check_name(name: &str) -> Result<&str, SaveError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(SaveError::Slot("A slot needs a name".into()));
    }
    if name.chars().count() > MAX_NAME {
        return Err(SaveError::Slot(format!(
            "A slot name can be at most {MAX_NAME} characters"
        )));
    }
    if name.chars().any(char::is_control) {
        return Err(SaveError::Slot(
            "A slot name cannot contain control characters".into(),
        ));
    }
    Ok(name)
}

// ---------------------------------------------------------------------------
// Metadata

/// `slot.ron`: what a slot holds, written after every save. Human-readable;
/// every field has a default, so older files still read.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SlotMeta {
    /// The name the player chose.
    pub name: String,
    pub scenario: Option<String>,
    pub map: Option<String>,
    pub seed: u64,
    /// When the slot was made, in seconds since the Unix epoch.
    pub created_at: u64,
    pub day: u64,
    /// Time of day, "14:05".
    pub time: String,
    pub tick: u64,
    pub port_class: String,
    /// Wallet balance in hundredths of a credit.
    pub wallet: i64,
    /// Real seconds played, over every session.
    pub played_secs: u64,
    /// When the slot was last saved; 0 before its first save.
    pub saved_at: u64,
    pub game_version: String,
    pub format_version: u32,
    /// "Truck Stop · Day 12 · 3 pads · 7 rooms".
    pub summary: String,
}

impl SlotMeta {
    /// The metadata of a slot as a save leaves it.
    pub fn after_save(&self, info: &SaveInfo) -> Self {
        Self {
            name: self.name.clone(),
            scenario: info.scenario.clone().or_else(|| self.scenario.clone()),
            map: Some(info.map.clone())
                .filter(|m| !m.is_empty())
                .or_else(|| self.map.clone()),
            seed: info.seed,
            created_at: self.created_at,
            day: info.day,
            time: info.time.clone(),
            tick: info.tick,
            port_class: info.port_class.clone(),
            wallet: info.wallet,
            played_secs: info.played_secs,
            saved_at: info.saved_at,
            game_version: GAME_VERSION.to_owned(),
            format_version: FORMAT_VERSION,
            summary: info.summary.clone(),
        }
    }
}

/// What a new slot is for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewSlot {
    pub name: String,
    /// Scenario id, or `None` for the server's default.
    pub scenario: Option<String>,
    /// Map id, or `None` for the first map.
    pub map: Option<String>,
    /// 0 for the usual game.
    pub seed: u64,
}

/// Whether a slot can be loaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SlotState {
    /// Its current save reads.
    Ready,
    /// Made, but not saved into yet.
    Empty,
    /// It cannot be loaded as it is; the reason, for the menu. Older saves
    /// in it may still load: see [`saves_in`].
    Unusable(String),
}

/// A slot, as listed.
#[derive(Clone, Debug, PartialEq)]
pub struct SlotEntry {
    pub id: SlotId,
    pub dir: PathBuf,
    /// The metadata; for a slot whose `slot.ron` is missing or unreadable,
    /// what the current save's header says, or only the folder name.
    pub meta: SlotMeta,
    pub state: SlotState,
}

impl SlotEntry {
    /// When it was last played, for sorting: the last save, or the folder's
    /// modification time for a slot never saved.
    pub fn last_played(&self) -> u64 {
        if self.meta.saved_at > 0 {
            return self.meta.saved_at;
        }
        fs::metadata(&self.dir)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(self.meta.created_at, |d| d.as_secs())
    }

    pub fn is_ready(&self) -> bool {
        self.state == SlotState::Ready
    }
}

fn read_meta(dir: &Path) -> Result<SlotMeta, String> {
    let text = fs::read_to_string(dir.join(META_FILE)).map_err(|err| err.to_string())?;
    ron::from_str(&text).map_err(|err| format!("{META_FILE} does not read: {err}"))
}

fn write_meta(dir: &Path, meta: &SlotMeta) -> Result<(), SaveError> {
    let text = ron::ser::to_string_pretty(meta, ron::ser::PrettyConfig::default())
        .map_err(|err| SaveError::Io(err.to_string()))?;
    write_atomic(dir, META_FILE, text.as_bytes(), || Ok(()))
}

// ---------------------------------------------------------------------------
// Files in a slot

/// Which save in a slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SaveKind {
    /// The latest save.
    Current,
    /// An older autosave, 1 the newest.
    Auto(u8),
    /// The last save a player asked for.
    Manual,
}

impl SaveKind {
    pub fn file_name(self) -> String {
        match self {
            SaveKind::Current => format!("current.{EXTENSION}"),
            SaveKind::Auto(n) => format!("auto-{n}.{EXTENSION}"),
            SaveKind::Manual => format!("manual.{EXTENSION}"),
        }
    }

    /// Every kind, the current save first.
    pub fn all() -> Vec<SaveKind> {
        let mut all = vec![SaveKind::Current];
        all.extend((1..=AUTOSAVES as u8).map(SaveKind::Auto));
        all.push(SaveKind::Manual);
        all
    }

    /// `current`, `auto-2`, `manual`.
    pub fn parse(text: &str) -> Option<SaveKind> {
        let text = text.trim().trim_end_matches(&format!(".{EXTENSION}"));
        match text {
            "current" => Some(SaveKind::Current),
            "manual" => Some(SaveKind::Manual),
            _ => text
                .strip_prefix("auto-")
                .and_then(|n| n.parse().ok())
                .filter(|n| (1..=AUTOSAVES as u8).contains(n))
                .map(SaveKind::Auto),
        }
    }

    pub fn label(self) -> String {
        match self {
            SaveKind::Current => "Latest save".into(),
            SaveKind::Auto(n) => format!("Autosave {n}"),
            SaveKind::Manual => "Last manual save".into(),
        }
    }
}

impl fmt::Display for SaveKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SaveKind::Current => f.write_str("current"),
            SaveKind::Auto(n) => write!(f, "auto-{n}"),
            SaveKind::Manual => f.write_str("manual"),
        }
    }
}

/// One save file in a slot.
#[derive(Clone, Debug, PartialEq)]
pub struct SaveEntry {
    pub kind: SaveKind,
    pub path: PathBuf,
    /// What its header says, or why it cannot be read.
    pub info: Result<SaveInfo, String>,
}

/// Reads the header of a save file, cheaply: only the first part of it.
pub fn read_save_header(path: &Path) -> Result<Header, SaveError> {
    let mut file = fs::File::open(path)?;
    let mut start = vec![0; 64 * 1024];
    let mut filled = 0;
    loop {
        let n = file.read(&mut start[filled..])?;
        filled += n;
        if n == 0 || filled == start.len() {
            break;
        }
    }
    start.truncate(filled);
    match format::read_header(&start) {
        // A header bigger than the first read: read the whole file.
        Err(SaveError::Corrupt(why)) if filled == 64 * 1024 && why.contains("cut short") => {
            format::read_header(&fs::read(path)?)
        }
        other => other,
    }
}

/// Reads a whole save file and checks it.
pub fn read_save(path: &Path) -> Result<format::SaveFile, SaveError> {
    let bytes =
        fs::read(path).map_err(|err| SaveError::Io(format!("{}: {err}", path.display())))?;
    format::read_file(&bytes)
}

/// Every save present in a slot folder, the current save first.
pub fn saves_in(dir: &Path) -> Vec<SaveEntry> {
    SaveKind::all()
        .into_iter()
        .map(|kind| (kind, dir.join(kind.file_name())))
        .filter(|(_, path)| path.is_file())
        .map(|(kind, path)| SaveEntry {
            kind,
            info: read_save_header(&path)
                .map(|h| h.info)
                .map_err(|err| err.to_string()),
            path,
        })
        .collect()
}

// ---------------------------------------------------------------------------
// The slot API

/// Every slot under the root, the most recently played first. Folders that
/// are not slots and files are skipped; a slot whose save cannot be read
/// is listed as [`SlotState::Unusable`] with the reason. A missing root is
/// an empty list.
pub fn list_slots(root: &SavesRoot) -> Vec<SlotEntry> {
    let Ok(read) = fs::read_dir(root.path()) else {
        return Vec::new();
    };
    let mut slots: Vec<SlotEntry> = read
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let id = SlotId::parse(&name)?;
            Some(slot_entry(root, id))
        })
        .collect();
    slots.sort_by(|a, b| {
        b.last_played()
            .cmp(&a.last_played())
            .then_with(|| a.id.cmp(&b.id))
    });
    slots
}

/// One slot by id.
pub fn find_slot(root: &SavesRoot, id: &SlotId) -> Result<SlotEntry, SaveError> {
    let dir = root.slot_dir(id);
    if !dir.is_dir() {
        return Err(SaveError::Slot(format!(
            "There is no slot `{id}` in {root}"
        )));
    }
    Ok(slot_entry(root, id.clone()))
}

/// A slot by name or id: what a player or a developer types.
pub fn find_slot_named(root: &SavesRoot, name: &str) -> Result<SlotEntry, SaveError> {
    if let Some(id) = SlotId::parse(name.trim())
        && root.slot_dir(&id).is_dir()
    {
        return find_slot(root, &id);
    }
    find_slot(root, &SlotId::from_name(name)?)
}

fn slot_entry(root: &SavesRoot, id: SlotId) -> SlotEntry {
    let dir = root.slot_dir(&id);
    let meta = read_meta(&dir);
    let current = dir.join(SaveKind::Current.file_name());
    let header = current.is_file().then(|| read_save_header(&current));
    let mut state = match &header {
        None => SlotState::Empty,
        Some(Ok(_)) => SlotState::Ready,
        Some(Err(err)) => SlotState::Unusable(err.to_string()),
    };
    let meta = match (meta, &header) {
        (Ok(meta), _) => meta,
        (Err(why), Some(Ok(header))) => {
            // The save reads; rebuild what the menu needs from it.
            let info = &header.info;
            let base = SlotMeta {
                name: if info.slot.is_empty() {
                    id.0.clone()
                } else {
                    info.slot.clone()
                },
                ..Default::default()
            };
            bevy::log::warn!("slot `{id}`: {why}; using the save's own header");
            base.after_save(info)
        }
        (Err(why), _) => {
            if state == SlotState::Empty {
                state = SlotState::Unusable(format!("not a slot: {why}"));
            }
            SlotMeta {
                name: id.0.clone(),
                ..Default::default()
            }
        }
    };
    SlotEntry {
        id,
        dir,
        meta,
        state,
    }
}

/// Makes a new, empty slot. Fails on a name already taken (by the same id)
/// or one that cannot name a folder.
pub fn create_slot(root: &SavesRoot, new: &NewSlot) -> Result<SlotEntry, SaveError> {
    let name = check_name(&new.name)?.to_owned();
    let id = SlotId::from_name(&name)?;
    let dir = root.slot_dir(&id);
    if dir.exists() {
        return Err(taken(root, &id, &name));
    }
    fs::create_dir_all(root.path())?;
    fs::create_dir(&dir).map_err(|err| match err.kind() {
        std::io::ErrorKind::AlreadyExists => taken(root, &id, &name),
        _ => SaveError::Io(format!("cannot make {}: {err}", dir.display())),
    })?;
    let meta = SlotMeta {
        name,
        scenario: new.scenario.clone(),
        map: new.map.clone(),
        seed: new.seed,
        created_at: now_secs(),
        game_version: GAME_VERSION.to_owned(),
        format_version: FORMAT_VERSION,
        summary: "New game, not saved yet".into(),
        ..Default::default()
    };
    write_meta(&dir, &meta)?;
    Ok(slot_entry(root, id))
}

fn taken(root: &SavesRoot, id: &SlotId, name: &str) -> SaveError {
    let existing = read_meta(&root.slot_dir(id))
        .map(|m| m.name)
        .unwrap_or_else(|_| id.0.clone());
    if existing == name {
        SaveError::Slot(format!("A slot named “{name}” already exists"))
    } else {
        SaveError::Slot(format!(
            "“{name}” is too close to the slot “{existing}”; choose another name"
        ))
    }
}

/// Renames a slot; its folder follows the new name. Returns the new entry.
pub fn rename_slot(root: &SavesRoot, id: &SlotId, name: &str) -> Result<SlotEntry, SaveError> {
    let old = find_slot(root, id)?;
    let name = check_name(name)?.to_owned();
    let new_id = SlotId::from_name(&name)?;
    if new_id != *id {
        let dir = root.slot_dir(&new_id);
        if dir.exists() {
            return Err(taken(root, &new_id, &name));
        }
        fs::rename(&old.dir, &dir)?;
    }
    let mut meta = old.meta;
    meta.name = name;
    write_meta(&root.slot_dir(&new_id), &meta)?;
    Ok(slot_entry(root, new_id))
}

/// Copies a slot, every save in it, under a new name: a base to experiment
/// on. Returns the copy.
pub fn duplicate_slot(root: &SavesRoot, id: &SlotId, name: &str) -> Result<SlotEntry, SaveError> {
    let old = find_slot(root, id)?;
    let name = check_name(name)?.to_owned();
    let new_id = SlotId::from_name(&name)?;
    let dir = root.slot_dir(&new_id);
    if dir.exists() {
        return Err(taken(root, &new_id, &name));
    }
    fs::create_dir(&dir)?;
    let copied = (|| -> Result<(), SaveError> {
        for kind in SaveKind::all() {
            let from = old.dir.join(kind.file_name());
            if from.is_file() {
                fs::copy(&from, dir.join(kind.file_name()))?;
            }
        }
        let mut meta = old.meta.clone();
        meta.name = name.clone();
        meta.created_at = now_secs();
        write_meta(&dir, &meta)
    })();
    if let Err(err) = copied {
        let _ = fs::remove_dir_all(&dir);
        return Err(err);
    }
    Ok(slot_entry(root, new_id))
}

/// Deletes a slot and every save in it.
pub fn delete_slot(root: &SavesRoot, id: &SlotId) -> Result<(), SaveError> {
    let slot = find_slot(root, id)?;
    // Only a folder directly under the root.
    if slot.dir.parent() != Some(root.path()) {
        return Err(SaveError::Slot(format!("`{id}` is not a slot folder")));
    }
    fs::remove_dir_all(&slot.dir)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Writing saves

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A temporary file name in a slot, unique in this process.
fn temp_name() -> String {
    format!(
        ".tmp-{}-{}.part",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

/// Writes `bytes` to `dir/name` atomically: a temporary file in the same
/// folder, flushed to disk, then renamed over. `before_rename` runs between
/// the two, for tests of a failure there.
fn write_atomic(
    dir: &Path,
    name: &str,
    bytes: &[u8],
    before_rename: impl FnOnce() -> std::io::Result<()>,
) -> Result<(), SaveError> {
    let temp = dir.join(temp_name());
    let result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        before_rename()?;
        fs::rename(&temp, dir.join(name))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.map_err(|err| SaveError::Io(format!("writing {}: {err}", dir.join(name).display())))
}

/// Links `to` to the same file as `from`, or copies it.
fn link_or_copy(dir: &Path, from: &str, to: &str) -> std::io::Result<()> {
    let temp = dir.join(temp_name());
    if fs::hard_link(dir.join(from), &temp).is_err() {
        fs::copy(dir.join(from), &temp)?;
    }
    fs::rename(&temp, dir.join(to))
}

/// Removes temporary files a crash left behind.
fn clear_temps(dir: &Path) {
    if let Ok(read) = fs::read_dir(dir) {
        for entry in read.flatten() {
            if entry.file_name().to_string_lossy().starts_with(".tmp-") {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

/// Writes a save into a slot: the new current save, kept as the newest
/// autosave or as the manual save by `reason`, older autosaves moved down,
/// and the metadata updated. Returns the size written.
pub fn write_save(
    root: &SavesRoot,
    id: &SlotId,
    bytes: &[u8],
    reason: SaveReason,
    info: &SaveInfo,
) -> Result<u64, SaveError> {
    write_save_with(root, id, bytes, reason, info, || Ok(()))
}

/// As [`write_save`], with a hook between writing the temporary file and
/// renaming it into place.
pub fn write_save_with(
    root: &SavesRoot,
    id: &SlotId,
    bytes: &[u8],
    reason: SaveReason,
    info: &SaveInfo,
    before_rename: impl FnOnce() -> std::io::Result<()>,
) -> Result<u64, SaveError> {
    let dir = root.slot_dir(id);
    if !dir.is_dir() {
        return Err(SaveError::Slot(format!(
            "There is no slot `{id}` in {root}"
        )));
    }
    clear_temps(&dir);
    let current = SaveKind::Current.file_name();
    write_atomic(&dir, &current, bytes, before_rename)?;
    match reason {
        SaveReason::Manual => {
            link_or_copy(&dir, &current, &SaveKind::Manual.file_name())?;
        }
        SaveReason::Autosave | SaveReason::NewDay | SaveReason::Shutdown => {
            for n in (1..AUTOSAVES as u8).rev() {
                let from = dir.join(SaveKind::Auto(n).file_name());
                if from.is_file() {
                    fs::rename(&from, dir.join(SaveKind::Auto(n + 1).file_name()))?;
                }
            }
            link_or_copy(&dir, &current, &SaveKind::Auto(1).file_name())?;
        }
    }
    let meta = read_meta(&dir).unwrap_or_else(|_| SlotMeta {
        name: info.slot.clone(),
        ..Default::default()
    });
    write_meta(&dir, &meta.after_save(info))?;
    Ok(bytes.len() as u64)
}

// ---------------------------------------------------------------------------
// Tests

/// A temporary folder removed on drop, for tests: saves never go to the
/// real saves folder from a test.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(label: &str) -> Self {
        static N: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "trashport-{label}-{}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.subsec_nanos())
        ));
        fs::create_dir_all(&path).expect("a temporary folder");
        Self(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// A saves root inside the folder.
    pub fn root(&self) -> SavesRoot {
        SavesRoot::new(self.0.join("saves"))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::{RawSection, write_file};

    fn new(name: &str) -> NewSlot {
        NewSlot {
            name: name.into(),
            scenario: Some("inherited_station".into()),
            map: Some("standard".into()),
            seed: 7,
        }
    }

    fn save_bytes(day: u64) -> (Vec<u8>, SaveInfo) {
        let info = SaveInfo {
            slot: "x".into(),
            day,
            summary: format!("Day {day}"),
            saved_at: now_secs(),
            ..Default::default()
        };
        let header = Header {
            game_version: GAME_VERSION.into(),
            info: info.clone(),
            ..Default::default()
        };
        let bytes = write_file(
            &header,
            &[RawSection {
                name: "test".into(),
                version: 1,
                data: vec![day as u8; 100],
            }],
        )
        .unwrap();
        (bytes, info)
    }

    #[test]
    fn names_make_safe_ids() {
        let id = |name: &str| SlotId::from_name(name).map(|id| id.0);
        assert_eq!(id("Promenade, day 5!").unwrap(), "promenade-day-5");
        assert_eq!(id("  Truck   Stop  ").unwrap(), "truck-stop");
        assert_eq!(id("Café Été").unwrap(), "cafe-ete");
        assert_eq!(id("../../etc/passwd").unwrap(), "etc-passwd");
        assert_eq!(id("CON").unwrap(), "con-slot");
        assert_eq!(
            id("日本").unwrap_err().to_string(),
            "“日本” cannot name a slot: use some letters or digits"
        );
        assert!(id("   ").is_err());
        assert!(id("!!!").is_err());
        assert!(id("a\nb").is_err());
        assert!(id(&"x".repeat(65)).is_err());
        assert_eq!(id(&"long name ".repeat(6)).unwrap().len(), 48);
        assert_eq!(
            SlotId::parse("promenade-day-5"),
            Some(SlotId("promenade-day-5".into()))
        );
        assert_eq!(SlotId::parse("Has Caps"), None);
        assert_eq!(SlotId::parse(".hidden"), None);
    }

    #[test]
    fn create_list_rename_duplicate_delete() {
        let temp = TempDir::new("slots");
        let root = temp.root();
        assert!(list_slots(&root).is_empty(), "a missing root lists nothing");

        let a = create_slot(&root, &new("Promenade day 5")).unwrap();
        assert_eq!(a.id.0, "promenade-day-5");
        assert_eq!(a.state, SlotState::Empty);
        assert_eq!(a.meta.name, "Promenade day 5");
        assert_eq!(a.meta.seed, 7);

        // Duplicates, exact or by id, are refused clearly.
        let err = create_slot(&root, &new("Promenade day 5")).unwrap_err();
        assert_eq!(
            err.to_string(),
            "A slot named “Promenade day 5” already exists"
        );
        let err = create_slot(&root, &new("promenade-DAY-5")).unwrap_err();
        assert!(
            err.to_string()
                .contains("too close to the slot “Promenade day 5”"),
            "{err}"
        );
        assert!(create_slot(&root, &new("???")).is_err());

        // Saving makes it ready and fills in the metadata.
        let (bytes, info) = save_bytes(5);
        write_save(&root, &a.id, &bytes, SaveReason::Manual, &info).unwrap();
        let a = find_slot(&root, &a.id).unwrap();
        assert_eq!(a.state, SlotState::Ready);
        assert_eq!(a.meta.day, 5);
        assert_eq!(a.meta.summary, "Day 5");
        assert_eq!(a.meta.name, "Promenade day 5", "the name survives a save");

        let b = create_slot(&root, &new("Second")).unwrap();
        // Rename: the folder follows.
        let renamed = rename_slot(&root, &b.id, "Second base").unwrap();
        assert_eq!(renamed.id.0, "second-base");
        assert!(!b.dir.exists());
        assert_eq!(renamed.meta.name, "Second base");
        assert!(
            rename_slot(&root, &renamed.id, "Promenade day 5").is_err(),
            "taken"
        );
        // Renaming to the same id only changes the name.
        let same = rename_slot(&root, &renamed.id, "SECOND BASE").unwrap();
        assert_eq!(
            (same.id.0.as_str(), same.meta.name.as_str()),
            ("second-base", "SECOND BASE")
        );

        // Duplicate copies every save.
        let copy = duplicate_slot(&root, &a.id, "Experiment").unwrap();
        assert_eq!(copy.state, SlotState::Ready);
        assert_eq!(copy.meta.name, "Experiment");
        assert_eq!(copy.meta.day, 5);
        assert!(copy.dir.join("manual.tsav").is_file());
        assert!(duplicate_slot(&root, &a.id, "Experiment").is_err());

        let listed: Vec<String> = list_slots(&root).into_iter().map(|s| s.id.0).collect();
        assert_eq!(listed.len(), 3);
        assert!(listed.contains(&"experiment".to_owned()));

        delete_slot(&root, &copy.id).unwrap();
        assert!(!copy.dir.exists());
        assert!(delete_slot(&root, &copy.id).is_err(), "already gone");
        assert_eq!(list_slots(&root).len(), 2);
        assert_eq!(
            find_slot_named(&root, "Promenade day 5").unwrap().id,
            find_slot_named(&root, "promenade-day-5").unwrap().id
        );
    }

    #[test]
    fn listing_tolerates_junk_and_reports_unusable_slots() {
        let temp = TempDir::new("junk");
        let root = temp.root();
        let good = create_slot(&root, &new("Good")).unwrap();
        let (bytes, info) = save_bytes(2);
        write_save(&root, &good.id, &bytes, SaveReason::Autosave, &info).unwrap();
        // Junk: a stray file, a folder that is not a slot, a hidden folder.
        fs::write(root.path().join("notes.txt"), "hello").unwrap();
        fs::create_dir(root.path().join("random-folder")).unwrap();
        fs::create_dir(root.path().join(".DS_Store_dir")).unwrap();
        fs::create_dir(root.path().join("Has Spaces")).unwrap();
        // A slot whose save is garbage.
        let bad = create_slot(&root, &new("Garbage")).unwrap();
        fs::write(bad.dir.join("current.tsav"), b"not a save at all").unwrap();
        // A slot from a newer game.
        let newer = create_slot(&root, &new("From the future")).unwrap();
        let mut future = bytes.clone();
        future[8..12].copy_from_slice(&(FORMAT_VERSION + 5).to_le_bytes());
        fs::write(newer.dir.join("current.tsav"), future).unwrap();
        // A slot whose metadata is gone but whose save reads.
        let lost = create_slot(&root, &new("Lost meta")).unwrap();
        write_save(&root, &lost.id, &bytes, SaveReason::Autosave, &info).unwrap();
        fs::remove_file(lost.dir.join(META_FILE)).unwrap();

        let slots = list_slots(&root);
        let state = |id: &str| {
            slots
                .iter()
                .find(|s| s.id.0 == id)
                .map(|s| s.state.clone())
                .unwrap_or_else(|| panic!("{id} listed"))
        };
        assert_eq!(state("good"), SlotState::Ready);
        assert_eq!(state("lost-meta"), SlotState::Ready);
        assert!(
            matches!(state("garbage"), SlotState::Unusable(why) if why.contains("not a Trashport save"))
        );
        assert!(
            matches!(state("from-the-future"), SlotState::Unusable(why) if why.contains("newer version"))
        );
        assert!(matches!(state("random-folder"), SlotState::Unusable(_)));
        assert_eq!(slots.len(), 5, "{slots:#?}");
    }

    #[test]
    fn saves_rotate_and_a_failed_write_keeps_the_last_one() {
        let temp = TempDir::new("rotate");
        let root = temp.root();
        let slot = create_slot(&root, &new("Rotate")).unwrap();
        let day = |kind: SaveKind| {
            read_save_header(&slot.dir.join(kind.file_name()))
                .map(|h| h.info.day)
                .ok()
        };
        for d in 1..=5 {
            let (bytes, info) = save_bytes(d);
            write_save(&root, &slot.id, &bytes, SaveReason::NewDay, &info).unwrap();
        }
        let (bytes, info) = save_bytes(6);
        write_save(&root, &slot.id, &bytes, SaveReason::Manual, &info).unwrap();
        assert_eq!(day(SaveKind::Current), Some(6));
        assert_eq!(day(SaveKind::Manual), Some(6));
        assert_eq!(day(SaveKind::Auto(1)), Some(5));
        assert_eq!(day(SaveKind::Auto(2)), Some(4));
        assert_eq!(day(SaveKind::Auto(3)), Some(3));
        let (bytes, info) = save_bytes(7);
        write_save(&root, &slot.id, &bytes, SaveReason::Autosave, &info).unwrap();
        assert_eq!(day(SaveKind::Current), Some(7));
        assert_eq!(day(SaveKind::Auto(1)), Some(7));
        assert_eq!(day(SaveKind::Auto(3)), Some(4));
        assert_eq!(day(SaveKind::Manual), Some(6));
        assert_eq!(saves_in(&slot.dir).len(), 5);

        // The power goes between writing and renaming.
        let (bytes, info) = save_bytes(8);
        let err = write_save_with(&root, &slot.id, &bytes, SaveReason::Autosave, &info, || {
            Err(std::io::Error::other("power cut"))
        })
        .unwrap_err();
        assert!(err.to_string().contains("power cut"), "{err}");
        assert_eq!(day(SaveKind::Current), Some(7), "the last save is intact");
        assert_eq!(find_slot(&root, &slot.id).unwrap().meta.day, 7);
        let leftovers: Vec<_> = fs::read_dir(&slot.dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(".tmp-"))
            .collect();
        assert!(leftovers.is_empty(), "no temporary file is left");
        // A temporary file a crash left is cleared by the next save.
        fs::write(slot.dir.join(".tmp-1-1.part"), b"half a save").unwrap();
        write_save(&root, &slot.id, &bytes, SaveReason::Autosave, &info).unwrap();
        assert!(!slot.dir.join(".tmp-1-1.part").exists());
        assert_eq!(day(SaveKind::Current), Some(8));
    }

    #[test]
    fn save_kinds_parse() {
        for kind in SaveKind::all() {
            assert_eq!(SaveKind::parse(&kind.to_string()), Some(kind));
            assert_eq!(SaveKind::parse(&kind.file_name()), Some(kind));
        }
        assert_eq!(SaveKind::parse("auto-9"), None);
    }
}
