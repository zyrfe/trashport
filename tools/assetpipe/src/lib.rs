//! Blender export pipeline for Trashport.
//!
//! Sources are `assets/blend/<category>/<id>.blend`. For each one the pipeline
//! writes `assets/models/<category>/<id>.glb` and a sidecar
//! `assets/models/<category>/<id>.meta.ron` (see [`Meta`]), following the asset
//! contract in CLAUDE.md. Exports are incremental: an asset is skipped when the
//! content hash of its .blend, the export script and [`PIPELINE_VERSION`] match
//! the last successful export, and every changed asset is exported in a single
//! Blender launch.
//!
//! Entry points: [`build_script_main`] for `build.rs`, [`run`] for everything
//! else, and the `assetpipe` binary (`cargo run -p assetpipe -- --help`).

mod blender;
mod cache;
mod discover;
pub mod glb;
mod meta;
pub mod validate;

#[doc(hidden)]
pub mod testutil;

pub use blender::{BlenderInfo, MIN_VERSION as MIN_BLENDER_VERSION};
pub use cache::PIPELINE_VERSION;
pub use discover::{Source, is_ignored_name};
pub use meta::{Bounds, Meta, Socket, blender_to_bevy};

use cache::{Cache, Decision, Entry, Outcome, Stamp};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::env;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The Blender-side export script, embedded so the pipeline never depends on
/// where the crate sources live.
pub const EXPORT_SCRIPT: &str = include_str!("../blender/export.py");

/// Where [`EXPORT_SCRIPT`] lives in the source tree, for `rerun-if-changed`.
pub const EXPORT_SCRIPT_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/blender/export.py");

/// Seconds Blender may spend per asset before it is killed.
const DEFAULT_TIMEOUT_PER_ASSET: u64 = 300;

// ---------------------------------------------------------------------------
// Public types

/// What [`run`] should do.
#[derive(Debug, Clone)]
pub struct Options {
    /// The `assets/` directory that holds `blend/` and `models/`.
    pub assets_dir: PathBuf,
    /// Blender executable. When `None`, `$BLENDER`, then PATH, then the
    /// standard install locations are searched.
    pub blender: Option<PathBuf>,
    /// Export everything, ignoring the cache.
    pub force: bool,
    /// Only this asset, as `category/id`.
    pub only: Option<String>,
    /// Validate without writing anything: no exports, no cache, no deletions.
    pub check: bool,
    /// Also render `<id>.icon.png` for props, structures and ships.
    pub icons: bool,
    /// Print progress to stderr.
    pub verbose: bool,
    /// How long Blender may spend per asset before it is killed.
    pub timeout_per_asset: Duration,
}

impl Options {
    pub fn new(assets_dir: impl Into<PathBuf>) -> Self {
        let secs = env::var("TRASHPORT_BLENDER_TIMEOUT")
            .ok()
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(DEFAULT_TIMEOUT_PER_ASSET);
        Options {
            assets_dir: assets_dir.into(),
            blender: None,
            force: false,
            only: None,
            check: false,
            icons: false,
            verbose: false,
            timeout_per_asset: Duration::from_secs(secs),
        }
    }
}

/// What happened to one asset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// Exported in this run.
    Exported,
    /// Nothing changed since the last export.
    UpToDate,
    /// `--check` only: changed since the last export. Validated, not written.
    OutOfDate,
    /// Not exported. `cached` means the file has not changed since an earlier
    /// attempt failed for the same reason, so Blender was not launched again.
    Failed { reason: String, cached: bool },
}

#[derive(Debug, Clone)]
pub struct AssetReport {
    pub category: String,
    pub id: String,
    pub source: PathBuf,
    pub status: Status,
    /// Validation warnings. Never fatal.
    pub warnings: Vec<String>,
    /// The sidecar, when there is a current export (or a checked one).
    pub meta: Option<Meta>,
}

impl AssetReport {
    pub fn name(&self) -> String {
        format!("{}/{}", self.category, self.id)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Report {
    pub assets: Vec<AssetReport>,
    /// Outputs deleted because their source is gone.
    pub removed: Vec<PathBuf>,
    /// Pipeline-level remarks: misplaced files, outputs that could not be removed.
    pub notes: Vec<String>,
    /// The Blender used, if one was needed and found.
    pub blender: Option<BlenderInfo>,
    /// Set when assets needed Blender and it could not be found or used.
    pub blender_error: Option<String>,
    pub blender_launches: u32,
    /// Blender's output for this run.
    pub log: Option<PathBuf>,
    pub elapsed: Duration,
}

impl Report {
    pub fn count(&self, pred: impl Fn(&Status) -> bool) -> usize {
        self.assets.iter().filter(|a| pred(&a.status)).count()
    }

    pub fn failed(&self) -> usize {
        self.count(|s| matches!(s, Status::Failed { .. }))
    }

    pub fn warnings(&self) -> usize {
        self.assets.iter().map(|a| a.warnings.len()).sum()
    }

    /// One line, for example "4 assets: 1 exported, 2 up to date, 1 failed (2.3 s, 1 Blender launch)".
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        for (label, n) in [
            ("exported", self.count(|s| *s == Status::Exported)),
            ("up to date", self.count(|s| *s == Status::UpToDate)),
            ("out of date", self.count(|s| *s == Status::OutOfDate)),
            ("failed", self.failed()),
        ] {
            if n > 0 {
                parts.push(format!("{n} {label}"));
            }
        }
        if !self.removed.is_empty() {
            parts.push(format!("{} removed", self.removed.len()));
        }
        let warnings = self.warnings();
        if warnings > 0 {
            parts.push(format!("{warnings} warning{}", plural(warnings)));
        }
        let n = self.assets.len();
        let launches = self.blender_launches as usize;
        format!(
            "{n} asset{}{}{} ({:.1} s, {launches} Blender launch{})",
            plural(n),
            if parts.is_empty() { "" } else { ": " },
            parts.join(", "),
            self.elapsed.as_secs_f64(),
            if launches == 1 { "" } else { "es" },
        )
    }
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// A fatal pipeline error: the assets directory is unreadable, `--only`
/// names nothing, and so on. Problems with individual assets are never errors;
/// they are reported per asset.
#[derive(Debug)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error(e.to_string())
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Paths inside the assets directory.
#[derive(Debug, Clone)]
pub struct Layout {
    pub assets: PathBuf,
    pub blend: PathBuf,
    pub models: PathBuf,
    pub cache: PathBuf,
}

impl Layout {
    pub fn new(assets: &Path) -> Self {
        Layout {
            assets: assets.to_path_buf(),
            blend: assets.join("blend"),
            models: assets.join("models"),
            cache: assets.join(".assetpipe-cache"),
        }
    }

    pub fn output(&self, category: &str, id: &str, suffix: &str) -> PathBuf {
        self.models.join(category).join(format!("{id}{suffix}"))
    }

    pub fn glb(&self, category: &str, id: &str) -> PathBuf {
        self.output(category, id, ".glb")
    }

    pub fn meta(&self, category: &str, id: &str) -> PathBuf {
        self.output(category, id, ".meta.ron")
    }

    pub fn icon(&self, category: &str, id: &str) -> PathBuf {
        self.output(category, id, ".icon.png")
    }
}

// ---------------------------------------------------------------------------
// Build script entry point

/// Entry point for `crates/game/build.rs`. Exports changed `.blend` files and
/// tells Cargo what to watch. Never fails the build: Blender missing, broken
/// files and even internal errors come out as `cargo:warning=` lines, and the
/// game falls back to placeholder boxes for anything not exported.
///
/// Environment: `TRASHPORT_SKIP_ASSETS=1` skips everything,
/// `BLENDER=<path>` picks Blender, `TRASHPORT_ASSET_ICONS=1` renders icons,
/// `TRASHPORT_ASSETS_DIR=<dir>` overrides the assets directory.
pub fn build_script_main() {
    let outcome = std::panic::catch_unwind(build_script);
    if outcome.is_err() {
        println!(
            "cargo:warning=assetpipe: internal error, assets were not exported; run `cargo run -p assetpipe` for details"
        );
    }
}

fn build_script() {
    for var in [
        "TRASHPORT_SKIP_ASSETS",
        "TRASHPORT_ASSETS_DIR",
        "TRASHPORT_ASSET_ICONS",
        "BLENDER",
    ] {
        println!("cargo:rerun-if-env-changed={var}");
    }
    if env_flag("TRASHPORT_SKIP_ASSETS") {
        return;
    }
    let start = env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .or_else(|| env::current_dir().ok());
    let assets = env::var_os("TRASHPORT_ASSETS_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| start.as_deref().and_then(locate_assets_dir));
    let Some(assets) = assets else {
        cargo_warning("assetpipe: could not find the assets directory; set TRASHPORT_ASSETS_DIR");
        return;
    };

    // Watch the sources. Until assets/blend exists, watch whatever exists
    // above it so its creation triggers a rerun.
    let blend = assets.join("blend");
    let watch = if blend.is_dir() || !assets.is_dir() {
        &blend
    } else {
        &assets
    };
    println!("cargo:rerun-if-changed={}", watch.display());
    if Path::new(EXPORT_SCRIPT_PATH).is_file() {
        println!("cargo:rerun-if-changed={EXPORT_SCRIPT_PATH}");
    }
    if !blend.is_dir() {
        return;
    }

    let mut opts = Options::new(&assets);
    opts.icons = env_flag("TRASHPORT_ASSET_ICONS");
    opts.verbose = true; // stderr ends up in Cargo's build log
    match run(&opts) {
        Ok(report) => {
            for line in build_warnings(&report) {
                cargo_warning(&line);
            }
            eprintln!("assetpipe: {}", report.summary());
        }
        Err(e) => cargo_warning(&format!("assetpipe: {e}")),
    }
}

/// The `cargo:warning` lines for a report: failures, warnings for assets
/// exported in this run, and pipeline notes. Up-to-date assets stay quiet.
pub fn build_warnings(report: &Report) -> Vec<String> {
    let mut lines = Vec::new();
    let mut blocked = Vec::new();
    for asset in &report.assets {
        match &asset.status {
            Status::Failed { reason, .. } if Some(reason) == report.blender_error.as_ref() => {
                blocked.push(asset.name())
            }
            Status::Failed { reason, .. } => {
                lines.push(format!("{}: not exported: {reason}", asset.name()))
            }
            Status::Exported => {}
            Status::UpToDate | Status::OutOfDate => continue,
        }
        for w in &asset.warnings {
            lines.push(format!("{}: {w}", asset.name()));
        }
    }
    if let Some(err) = &report.blender_error
        && !blocked.is_empty()
    {
        let shown: Vec<&str> = blocked.iter().take(5).map(String::as_str).collect();
        let more = if blocked.len() > 5 {
            format!(" and {} more", blocked.len() - 5)
        } else {
            String::new()
        };
        lines.push(format!(
            "assetpipe: {err}. {} asset{} not exported ({}{more}); existing exports are kept and missing models show as placeholder boxes",
            blocked.len(),
            plural(blocked.len()),
            shown.join(", "),
        ));
    }
    for note in &report.notes {
        if Some(note) != report.blender_error.as_ref() {
            lines.push(format!("assetpipe: {note}"));
        }
    }
    lines
}

fn cargo_warning(line: &str) {
    let line = line.replace(['\r', '\n'], " ");
    println!("cargo:warning={line}");
}

fn env_flag(name: &str) -> bool {
    env::var(name).is_ok_and(|v| {
        let v = v.trim().to_ascii_lowercase();
        !v.is_empty() && v != "0" && v != "false" && v != "no" && v != "off"
    })
}

/// Finds Blender the way [`run`] does: `explicit`, then `$BLENDER`, then PATH,
/// then the standard install locations. Launches it once to read its version.
pub fn locate_blender(explicit: Option<&Path>) -> Result<BlenderInfo, String> {
    blender::find(explicit, None)
}

/// Finds `assets/` from a directory inside the repository: the `assets`
/// folder next to the workspace `Cargo.toml`, or failing that the nearest
/// ancestor with an `assets/blend` folder.
pub fn locate_assets_dir(start: &Path) -> Option<PathBuf> {
    for dir in start.ancestors() {
        let manifest = dir.join("Cargo.toml");
        if let Ok(text) = fs::read_to_string(&manifest)
            && text.lines().any(|l| l.trim() == "[workspace]")
        {
            return Some(dir.join("assets"));
        }
    }
    start
        .ancestors()
        .map(|d| d.join("assets"))
        .find(|a| a.join("blend").is_dir())
}

// ---------------------------------------------------------------------------
// The pipeline

/// Exports what changed and reports on every asset.
pub fn run(opts: &Options) -> Result<Report> {
    let started = Instant::now();
    let assets = std::path::absolute(&opts.assets_dir).unwrap_or_else(|_| opts.assets_dir.clone());
    let layout = Layout::new(&assets);
    if !layout.assets.is_dir() {
        return Err(Error(format!(
            "assets directory {} does not exist",
            layout.assets.display()
        )));
    }
    let found = discover::discover(&layout.blend)
        .map_err(|e| Error(format!("cannot read {}: {e}", layout.blend.display())))?;
    let mut report = Report {
        notes: found.notes.clone(),
        ..Report::default()
    };

    let sources: Vec<Source> = match &opts.only {
        None => found.sources.clone(),
        Some(only) => {
            let want = normalize_only(only);
            let picked: Vec<Source> = found
                .sources
                .iter()
                .filter(|s| s.name() == want)
                .cloned()
                .collect();
            if picked.is_empty() {
                return Err(Error(format!(
                    "no source for `{want}`: expected {}",
                    layout.blend.join(format!("{want}.blend")).display()
                )));
            }
            picked
        }
    };

    // One run at a time per assets directory (cargo build and rust-analyzer
    // both run build scripts). The OS drops the lock if we die.
    let _lock = if opts.check || !found.source_dir_exists {
        None
    } else {
        lock(&layout.cache, opts.verbose, &mut report)
    };

    let script_hash = cache::script_hash(EXPORT_SCRIPT);
    let cache = Cache::new(&layout.cache);
    let ctx = Ctx {
        opts,
        layout: &layout,
        cache: &cache,
        script_hash: &script_hash,
    };
    let mut work = Vec::new();
    for src in sources {
        match ctx.plan(src) {
            Plan::Done(asset) => report.assets.push(asset),
            Plan::Work(w) => work.push(w),
        }
    }
    if !work.is_empty() {
        ctx.export(work, &mut report);
    }
    if opts.only.is_none() && found.source_dir_exists {
        ctx.clean_orphans(&found.sources, &mut report);
    }
    report
        .assets
        .sort_by(|a, b| (&a.category, &a.id).cmp(&(&b.category, &b.id)));
    report.elapsed = started.elapsed();
    Ok(report)
}

/// Accepts `props/crate`, `props/crate.blend` or `assets/blend/props/crate.blend`.
fn normalize_only(only: &str) -> String {
    let only = only.replace('\\', "/");
    let only = only.trim_matches('/').trim_end_matches(".blend");
    let parts: Vec<&str> = only.split('/').filter(|p| !p.is_empty()).collect();
    match parts.len() {
        0 | 1 => only.to_owned(),
        n => format!("{}/{}", parts[n - 2], parts[n - 1]),
    }
}

struct Lock(#[allow(dead_code)] fs::File);

fn lock(cache_dir: &Path, verbose: bool, report: &mut Report) -> Option<Lock> {
    let file = fs::create_dir_all(cache_dir).and_then(|_| {
        fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(cache_dir.join("lock"))
    });
    let file = match file {
        Ok(f) => f,
        Err(e) => {
            report.notes.push(format!(
                "could not create the cache lock ({e}); continuing without it"
            ));
            return None;
        }
    };
    match file.try_lock() {
        Ok(()) => Some(Lock(file)),
        Err(fs::TryLockError::WouldBlock) => {
            if verbose {
                eprintln!(
                    "assetpipe: waiting for another export of this assets directory to finish"
                );
            }
            match file.lock() {
                Ok(()) => Some(Lock(file)),
                Err(_) => None,
            }
        }
        Err(fs::TryLockError::Error(_)) => None, // filesystem without locks
    }
}

/// Writes through a temporary file so readers never see half a file.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".tmp-{}", std::process::id()));
    let tmp = PathBuf::from(tmp);
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

/// Moves a file into place, replacing what is there.
fn move_file(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    fs::copy(from, to)?;
    let _ = fs::remove_file(from);
    Ok(())
}

fn unique_suffix() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{}-{nanos}", std::process::id())
}

/// What the export script reports for one job.
#[derive(Debug, Default, Deserialize)]
struct RawResult {
    ok: bool,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    warnings: Vec<String>,
    #[serde(default)]
    deps: Vec<String>,
    #[serde(default)]
    triangles: Option<u32>,
    #[serde(default)]
    bounds: Option<RawBounds>,
    #[serde(default)]
    sockets: BTreeMap<String, RawSocket>,
    #[serde(default)]
    animations: Vec<String>,
    #[serde(default)]
    icon: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct RawBounds {
    min: [f64; 3],
    max: [f64; 3],
}

#[derive(Debug, Deserialize)]
struct RawSocket {
    matrix: [[f64; 4]; 4],
}

/// One entry in the jobs file the export script reads.
#[derive(Debug, Clone, Serialize)]
struct Job {
    blend: PathBuf,
    category: String,
    id: String,
    glb: PathBuf,
    result: PathBuf,
    icon: Option<PathBuf>,
}

#[derive(Serialize)]
struct JobsFile<'a> {
    protocol: u32,
    started: PathBuf,
    jobs: Vec<&'a Job>,
}

/// An asset that needs Blender.
struct Work {
    src: Source,
    prev: Option<Entry>,
    blend: Stamp,
    /// Only the icon is missing; the export itself is current.
    icon_only: bool,
    want_icon: bool,
    /// Changed since the last export (false when only `--force` sent it here).
    stale: bool,
}

enum Plan {
    Done(AssetReport),
    Work(Work),
}

struct Ctx<'a> {
    opts: &'a Options,
    layout: &'a Layout,
    cache: &'a Cache,
    script_hash: &'a str,
}

fn report(src: &Source, status: Status, warnings: Vec<String>, meta: Option<Meta>) -> AssetReport {
    AssetReport {
        category: src.category.clone(),
        id: src.id.clone(),
        source: src.path.clone(),
        status,
        warnings,
        meta,
    }
}

impl Ctx<'_> {
    /// How a file is named in cache keys: relative to the assets directory
    /// with forward slashes when inside it, so keys agree across machines.
    fn key_name(&self, path: &Path) -> String {
        match path.strip_prefix(&self.layout.assets) {
            Ok(rel) => rel.to_string_lossy().replace('\\', "/"),
            Err(_) => path.to_string_lossy().into_owned(),
        }
    }

    fn key_path(&self, name: &str) -> PathBuf {
        let p = Path::new(name);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            self.layout.assets.join(p)
        }
    }

    fn stamp_deps(&self, names: &[String], previous: &[Stamp]) -> Vec<Stamp> {
        names
            .iter()
            .map(|name| {
                let prev = previous.iter().find(|p| &p.name == name);
                cache::stamp_dependency(&self.key_path(name), name.clone(), prev)
            })
            .collect()
    }

    fn key(&self, src: &Source, blend: &Stamp, deps: &[Stamp]) -> String {
        cache::compute_key(self.script_hash, &src.name(), blend, deps)
    }

    fn plan(&self, src: Source) -> Plan {
        let opts = self.opts;
        let mut prev = self.cache.load(&src.category, &src.id);
        let blend = match cache::stamp(
            &src.path,
            self.key_name(&src.path),
            prev.as_ref().map(|e| &e.blend),
        ) {
            Ok(s) => s,
            Err(e) => {
                let reason = format!("cannot read the source: {e}");
                return Plan::Done(report(
                    &src,
                    Status::Failed {
                        reason,
                        cached: false,
                    },
                    vec![],
                    None,
                ));
            }
        };
        let (dep_names, prev_deps) = match &prev {
            Some(e) => (
                e.deps.iter().map(|d| d.name.clone()).collect::<Vec<_>>(),
                e.deps.clone(),
            ),
            None => (Vec::new(), Vec::new()),
        };
        let deps = self.stamp_deps(&dep_names, &prev_deps);
        let key = self.key(&src, &blend, &deps);
        let glb = self.layout.glb(&src.category, &src.id);
        let mut decision = cache::decide(prev.as_ref(), &key, glb.is_file(), opts.force);

        // No usable cache entry (fresh clone, cleared cache), but the export
        // on disk records that it was made from exactly these inputs.
        if decision == Decision::Export
            && !opts.force
            && glb::recorded_key(&glb).as_deref() == Some(key.as_str())
            && let Ok(text) = fs::read_to_string(self.layout.meta(&src.category, &src.id))
            && let Ok(meta) = Meta::from_ron(&text)
        {
            let entry = Entry {
                pipeline: PIPELINE_VERSION,
                key: key.clone(),
                blend: blend.clone(),
                deps: deps.clone(),
                outcome: Outcome::Exported { meta },
                warnings: Vec::new(),
                icon_key: None,
            };
            if !opts.check {
                let _ = self.cache.save(&src.category, &src.id, &entry);
            }
            prev = Some(entry);
            decision = Decision::UpToDate;
        }

        let want_icon = opts.icons && !opts.check && validate::wants_icon(&src.category);
        // With --force, remember whether the asset had actually changed.
        let stale = !opts.force
            || cache::decide(prev.as_ref(), &key, glb.is_file(), false) != Decision::UpToDate;
        match decision {
            Decision::Export => Plan::Work(Work {
                src,
                prev,
                blend,
                icon_only: false,
                want_icon,
                stale,
            }),
            Decision::KnownFailure(reason) => {
                let mut entry = prev.expect("a known failure has an entry");
                self.refresh_stamps(&src, &mut entry, blend, deps);
                Plan::Done(report(
                    &src,
                    Status::Failed {
                        reason,
                        cached: true,
                    },
                    entry.warnings,
                    None,
                ))
            }
            Decision::UpToDate => {
                let mut entry = prev.expect("an up-to-date asset has an entry");
                self.refresh_stamps(&src, &mut entry, blend.clone(), deps);
                let Outcome::Exported { meta } = &entry.outcome else {
                    unreachable!("decide() checked this")
                };
                let mut warnings = entry.warnings.clone();
                let meta_path = self.layout.meta(&src.category, &src.id);
                if !opts.check
                    && !meta_path.is_file()
                    && let Err(e) = write_atomic(&meta_path, meta.to_ron().as_bytes())
                {
                    warnings.push(format!("could not rewrite the missing sidecar: {e}"));
                }
                let icon_current = entry.icon_key.as_deref() == Some(key.as_str())
                    && self.layout.icon(&src.category, &src.id).is_file();
                if want_icon && !icon_current {
                    return Plan::Work(Work {
                        src,
                        prev: Some(entry),
                        blend,
                        icon_only: true,
                        want_icon,
                        stale: false,
                    });
                }
                let meta = Some(meta.clone());
                Plan::Done(report(&src, Status::UpToDate, warnings, meta))
            }
        }
    }

    /// Saves new size/mtime memos so an mtime-only change is hashed once.
    fn refresh_stamps(&self, src: &Source, entry: &mut Entry, blend: Stamp, deps: Vec<Stamp>) {
        if self.opts.check || (entry.blend == blend && entry.deps == deps) {
            entry.blend = blend;
            entry.deps = deps;
            return;
        }
        entry.blend = blend;
        entry.deps = deps;
        let _ = self.cache.save(&src.category, &src.id, entry);
    }

    fn export(&self, work: Vec<Work>, report: &mut Report) {
        let opts = self.opts;
        let memo = (!opts.check).then(|| self.layout.cache.join("blender.json"));
        let found = blender::find(opts.blender.as_deref(), memo.as_deref()).and_then(|info| {
            match blender::parse_version(&format!("Blender {}", info.version)) {
                Some((_, v)) if v < blender::MIN_VERSION => Err(format!(
                    "Blender {} at {} is too old; assetpipe needs {}.{} or newer",
                    info.version,
                    info.path.display(),
                    blender::MIN_VERSION.0,
                    blender::MIN_VERSION.1
                )),
                _ => Ok(info),
            }
        });
        let info = match found {
            Ok(info) => info,
            Err(err) => {
                report.notes.push(err.clone());
                report.blender_error = Some(err.clone());
                for w in work {
                    report.assets.push(self.not_run(w, &err));
                }
                return;
            }
        };
        if opts.verbose {
            eprintln!(
                "assetpipe: using Blender {} at {} (found via {})",
                info.version,
                info.path.display(),
                info.found_via
            );
            let verb = if opts.check { "checking" } else { "exporting" };
            eprintln!(
                "assetpipe: {verb} {} asset{}",
                work.len(),
                plural(work.len())
            );
        }
        report.blender = Some(info.clone());

        let run_id = unique_suffix();
        let (work_dir, log) = if opts.check {
            (
                env::temp_dir().join(format!("assetpipe-check-{run_id}")),
                env::temp_dir().join("assetpipe-check-blender.log"),
            )
        } else {
            (
                self.layout.cache.join("staging").join(&run_id),
                self.layout.cache.join("blender.log"),
            )
        };
        let script = work_dir.join("export.py");
        let setup = fs::create_dir_all(&work_dir)
            .and_then(|_| fs::write(&script, EXPORT_SCRIPT))
            .and_then(|_| fs::write(&log, format!("assetpipe run {run_id}\n")));
        if let Err(e) = setup {
            let err = format!("could not prepare {}: {e}", work_dir.display());
            for w in work {
                report.assets.push(self.not_run(w, &err));
            }
            return;
        }
        report.log = Some(log.clone());

        let jobs: Vec<Job> = work
            .iter()
            .enumerate()
            .map(|(i, w)| Job {
                blend: std::path::absolute(&w.src.path).unwrap_or_else(|_| w.src.path.clone()),
                category: w.src.category.clone(),
                id: w.src.id.clone(),
                glb: work_dir.join(format!("{i}.glb")),
                result: work_dir.join(format!("{i}.json")),
                icon: w.want_icon.then(|| work_dir.join(format!("{i}.png"))),
            })
            .collect();
        let results = run_jobs(
            &info.path,
            &script,
            &jobs,
            &work_dir,
            &log,
            opts.timeout_per_asset,
            report,
        );
        for ((w, job), result) in work.into_iter().zip(&jobs).zip(results) {
            let asset = self.finish(w, job, result);
            report.assets.push(asset);
        }
        let _ = fs::remove_dir_all(&work_dir);
        if !opts.check {
            let _ = fs::remove_dir(self.layout.cache.join("staging"));
        }
    }

    /// Report for work that never reached Blender.
    fn not_run(&self, w: Work, reason: &str) -> AssetReport {
        if w.icon_only {
            let entry = w.prev.expect("icon-only work has an entry");
            let meta = match entry.outcome {
                Outcome::Exported { meta } => Some(meta),
                Outcome::Failed { .. } => None,
            };
            let mut warnings = entry.warnings;
            warnings.push(format!("icon not rendered: {reason}"));
            return report(&w.src, Status::UpToDate, warnings, meta);
        }
        report(
            &w.src,
            Status::Failed {
                reason: reason.to_owned(),
                cached: false,
            },
            vec![],
            None,
        )
    }

    fn finish(&self, w: Work, job: &Job, result: Result<RawResult, String>) -> AssetReport {
        let opts = self.opts;
        let src = &w.src;
        let raw = match result {
            Ok(raw) => raw,
            Err(reason) => return self.not_run(w, &reason),
        };
        let deps = self.stamp_deps(
            &raw.deps
                .iter()
                .map(|d| self.key_name(Path::new(d)))
                .collect::<Vec<_>>(),
            &[],
        );
        let key = self.key(src, &w.blend, &deps);
        let source_stable = cache::unchanged_since(&src.path, &w.blend);

        if !raw.ok {
            let reason = raw
                .error
                .unwrap_or_else(|| "the export script gave no reason".to_owned());
            if w.icon_only {
                return self.not_run(w, &reason);
            }
            if !opts.check && source_stable {
                let entry = Entry {
                    pipeline: PIPELINE_VERSION,
                    key,
                    blend: w.blend.clone(),
                    deps,
                    outcome: Outcome::Failed {
                        reason: reason.clone(),
                    },
                    warnings: raw.warnings.clone(),
                    icon_key: None,
                };
                let _ = self.cache.save(&src.category, &src.id, &entry);
            }
            return report(
                src,
                Status::Failed {
                    reason,
                    cached: false,
                },
                raw.warnings,
                None,
            );
        }

        let (meta, mut warnings) = match build_meta(src, &raw) {
            Ok(m) => m,
            Err(reason) => {
                return report(
                    src,
                    Status::Failed {
                        reason,
                        cached: false,
                    },
                    raw.warnings,
                    None,
                );
            }
        };
        warnings.extend(validate::check(&meta));
        let icon_rendered =
            raw.icon == Some(true) && job.icon.as_ref().is_some_and(|p| p.is_file());

        if opts.check {
            let status = if w.stale {
                Status::OutOfDate
            } else {
                Status::UpToDate
            };
            return report(src, status, warnings, Some(meta));
        }

        if w.icon_only {
            let mut entry = w.prev.expect("icon-only work has an entry");
            let mut warnings = entry.warnings.clone();
            if icon_rendered {
                let icon = job.icon.as_ref().expect("checked above");
                match move_file(icon, &self.layout.icon(&src.category, &src.id)) {
                    Ok(()) => {
                        entry.icon_key = Some(entry.key.clone());
                        let _ = self.cache.save(&src.category, &src.id, &entry);
                    }
                    Err(e) => warnings.push(format!("could not write the icon: {e}")),
                }
            } else {
                warnings.extend(raw.warnings.into_iter().filter(|w| w.starts_with("icon")));
            }
            let meta = match entry.outcome {
                Outcome::Exported { meta } => Some(meta),
                Outcome::Failed { .. } => None,
            };
            return report(src, Status::UpToDate, warnings, meta);
        }

        // Write the outputs: glb (stamped with its key), sidecar, icon.
        let staged_meta = job.result.with_extension("meta.ron");
        let written = glb::record_key(&job.glb, &key)
            .and_then(|_| fs::write(&staged_meta, meta.to_ron()))
            .and_then(|_| move_file(&job.glb, &self.layout.glb(&src.category, &src.id)))
            .and_then(|_| move_file(&staged_meta, &self.layout.meta(&src.category, &src.id)));
        if let Err(e) = written {
            let reason = format!("could not write the outputs: {e}");
            return report(
                src,
                Status::Failed {
                    reason,
                    cached: false,
                },
                warnings,
                None,
            );
        }
        let mut icon_key = None;
        if icon_rendered {
            let icon = job.icon.as_ref().expect("checked above");
            match move_file(icon, &self.layout.icon(&src.category, &src.id)) {
                Ok(()) => icon_key = Some(key.clone()),
                Err(e) => warnings.push(format!("could not write the icon: {e}")),
            }
        }

        if source_stable {
            let entry = Entry {
                pipeline: PIPELINE_VERSION,
                key,
                blend: w.blend.clone(),
                deps,
                outcome: Outcome::Exported { meta: meta.clone() },
                warnings: warnings.clone(),
                icon_key,
            };
            if let Err(e) = self.cache.save(&src.category, &src.id, &entry) {
                warnings.push(format!("could not update the cache: {e}"));
            }
        } else {
            self.cache.remove(&src.category, &src.id);
            warnings.push(
                "the .blend changed during the export; it will be exported again next run"
                    .to_owned(),
            );
        }
        report(src, Status::Exported, warnings, Some(meta))
    }

    fn clean_orphans(&self, sources: &[Source], report: &mut Report) {
        let orphans = match discover::find_orphans(&self.layout.models, sources) {
            Ok(o) => o,
            Err(e) => {
                report
                    .notes
                    .push(format!("could not look for stale exports: {e}"));
                return;
            }
        };
        let mut touched_dirs = Vec::new();
        for path in orphans {
            let shown = self.key_name(&path);
            if self.opts.check {
                report
                    .notes
                    .push(format!("would remove {shown} (its source is gone)"));
                continue;
            }
            match fs::remove_file(&path) {
                Ok(()) => {
                    if let Some(dir) = path.parent()
                        && !touched_dirs.iter().any(|d: &PathBuf| d == dir)
                    {
                        touched_dirs.push(dir.to_path_buf());
                    }
                    report.removed.push(path);
                }
                Err(e) => report.notes.push(format!("could not remove {shown}: {e}")),
            }
        }
        if self.opts.check {
            return;
        }
        for dir in touched_dirs {
            let _ = fs::remove_dir(dir); // only succeeds when empty
        }
        let live: Vec<(String, String)> = sources
            .iter()
            .map(|s| (s.category.clone(), s.id.clone()))
            .collect();
        for (category, id) in self.cache.stale_entries(&live) {
            self.cache.remove(&category, &id);
        }
    }
}

fn build_meta(src: &Source, raw: &RawResult) -> Result<(Meta, Vec<String>), String> {
    let bounds = raw
        .bounds
        .as_ref()
        .ok_or("the export script reported no bounds")?;
    let mut warnings = raw.warnings.clone();
    let mut sockets = BTreeMap::new();
    for (name, s) in &raw.sockets {
        let (socket, has_yaw) = meta::socket_from_blender(&s.matrix);
        if !has_yaw {
            warnings.push(format!(
                "socket '{name}' points straight up or down, so its yaw is 0"
            ));
        }
        sockets.insert(name.clone(), socket);
    }
    let meta = Meta {
        id: src.id.clone(),
        category: src.category.clone(),
        bounds: meta::bounds_from_blender(bounds.min, bounds.max),
        sockets,
        animations: raw.animations.clone(),
        triangles: raw.triangles.unwrap_or(0),
    };
    Ok((meta, warnings))
}

/// Runs every job, relaunching Blender for the rest if it dies part way.
/// Results come back in job order.
fn run_jobs(
    blender: &Path,
    script: &Path,
    jobs: &[Job],
    work_dir: &Path,
    log: &Path,
    per_asset: Duration,
    report: &mut Report,
) -> Vec<Result<RawResult, String>> {
    let mut results: Vec<Option<Result<RawResult, String>>> = jobs.iter().map(|_| None).collect();
    let mut pending: Vec<usize> = (0..jobs.len()).collect();
    let see_log = format!("see {}", log.display());
    while !pending.is_empty() {
        let attempt = report.blender_launches;
        let started = work_dir.join(format!("started-{attempt}"));
        let jobs_file = work_dir.join(format!("jobs-{attempt}.json"));
        let spec = JobsFile {
            protocol: 1,
            started: started.clone(),
            jobs: pending.iter().map(|&i| &jobs[i]).collect(),
        };
        let written = serde_json::to_vec_pretty(&spec)
            .map_err(io::Error::other)
            .and_then(|bytes| fs::write(&jobs_file, bytes));
        if let Err(e) = written {
            for &i in &pending {
                results[i] = Some(Err(format!("could not write the job list: {e}")));
            }
            break;
        }
        let timeout = Duration::from_secs(60) + per_asset * pending.len() as u32;
        report.blender_launches += 1;
        let end = match blender::run_batch(blender, script, &jobs_file, log, timeout) {
            Ok(end) => end,
            Err(e) => {
                for &i in &pending {
                    results[i] = Some(Err(format!("could not start Blender: {e}")));
                }
                break;
            }
        };
        let script_started = started.is_file();
        let mut next = Vec::new();
        let mut blamed = false;
        for &i in &pending {
            match fs::read(&jobs[i].result) {
                Ok(bytes) => {
                    results[i] = Some(
                        serde_json::from_slice::<RawResult>(&bytes)
                            .map_err(|e| format!("unreadable result from the export script: {e}")),
                    );
                }
                Err(_) if !script_started => {
                    results[i] = Some(Err(format!(
                        "{} before the export script started; {see_log}",
                        end.describe()
                    )));
                }
                Err(_) if !blamed => {
                    // Jobs run in order, so the first one without a result is
                    // the one Blender was working on.
                    blamed = true;
                    results[i] = Some(Err(format!(
                        "{} while exporting this file; {see_log}",
                        end.describe()
                    )));
                }
                Err(_) => next.push(i),
            }
        }
        pending = next;
    }
    results
        .into_iter()
        .map(|r| r.unwrap_or_else(|| Err("not attempted".to_owned())))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    #[test]
    fn only_accepts_several_spellings() {
        assert_eq!(normalize_only("props/crate"), "props/crate");
        assert_eq!(normalize_only("props/crate.blend"), "props/crate");
        assert_eq!(
            normalize_only("assets/blend/props/crate.blend"),
            "props/crate"
        );
        assert_eq!(normalize_only(r"props\crate"), "props/crate");
        assert_eq!(normalize_only("crate"), "crate");
    }

    #[test]
    fn locates_assets_next_to_the_workspace_manifest() {
        let tmp = TempDir::new("locate");
        let root = tmp.path();
        fs::write(root.join("Cargo.toml"), "[workspace]\nmembers = []\n").unwrap();
        fs::create_dir_all(root.join("crates/game")).unwrap();
        fs::write(
            root.join("crates/game/Cargo.toml"),
            "[package]\nname = \"game\"\n",
        )
        .unwrap();
        assert_eq!(
            locate_assets_dir(&root.join("crates/game")),
            Some(root.join("assets"))
        );
    }

    #[test]
    fn missing_blender_is_a_warning_not_an_error() {
        let tmp = TempDir::new("noblender");
        let assets = tmp.path().join("assets");
        let src = assets.join("blend/props/crate.blend");
        fs::create_dir_all(src.parent().unwrap()).unwrap();
        fs::write(&src, b"BLENDER-not-really").unwrap();
        let mut opts = Options::new(&assets);
        opts.blender = Some(tmp.path().join("no/such/blender"));
        let report = run(&opts).expect("a missing Blender is not fatal");
        assert_eq!(report.blender_launches, 0);
        assert_eq!(report.failed(), 1);
        let err = report.blender_error.clone().unwrap();
        assert!(err.contains("does not exist"), "{err}");
        let lines = build_warnings(&report);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(
            lines[0].contains("1 asset not exported (props/crate)"),
            "{lines:?}"
        );
        assert!(!assets.join("models").exists(), "nothing written");
    }

    #[test]
    fn empty_assets_dir_is_fine_and_writes_nothing() {
        let tmp = TempDir::new("empty");
        let report = run(&Options::new(tmp.path())).unwrap();
        assert!(report.assets.is_empty());
        assert!(!tmp.path().join(".assetpipe-cache").exists());
        assert!(run(&Options::new(tmp.path().join("nope"))).is_err());
    }

    #[test]
    fn orphans_are_removed_with_their_cache_entries() {
        let tmp = TempDir::new("orphan-run");
        let assets = tmp.path();
        fs::create_dir_all(assets.join("blend/props")).unwrap();
        fs::create_dir_all(assets.join("models/props")).unwrap();
        fs::create_dir_all(assets.join("models/ghosts")).unwrap();
        for f in [
            "models/props/gone.glb",
            "models/props/gone.meta.ron",
            "models/ghosts/boo.glb",
            "models/props/keep.txt",
        ] {
            fs::write(assets.join(f), b"x").unwrap();
        }
        let cache = Cache::new(&assets.join(".assetpipe-cache"));
        fs::create_dir_all(assets.join(".assetpipe-cache/entries/props")).unwrap();
        fs::write(cache.path("props", "gone"), b"{}").unwrap();

        let mut check = Options::new(assets);
        check.check = true;
        let report = run(&check).unwrap();
        assert!(report.removed.is_empty());
        assert_eq!(
            report
                .notes
                .iter()
                .filter(|n| n.starts_with("would remove"))
                .count(),
            3
        );
        assert!(assets.join("models/props/gone.glb").exists());

        let report = run(&Options::new(assets)).unwrap();
        assert_eq!(report.removed.len(), 3);
        assert!(!assets.join("models/props/gone.glb").exists());
        assert!(
            !assets.join("models/ghosts").exists(),
            "emptied category folder removed"
        );
        assert!(
            assets.join("models/props/keep.txt").exists(),
            "foreign files are left alone"
        );
        assert!(!cache.path("props", "gone").exists());
    }

    #[test]
    fn summary_line() {
        let mut r = Report::default();
        r.assets.push(AssetReport {
            category: "props".into(),
            id: "a".into(),
            source: PathBuf::new(),
            status: Status::Exported,
            warnings: vec!["w".into()],
            meta: None,
        });
        r.blender_launches = 1;
        assert_eq!(
            r.summary(),
            "1 asset: 1 exported, 1 warning (0.0 s, 1 Blender launch)"
        );
    }

    /// A stand-in for Blender that dies after the first job on its first
    /// launch, then behaves. Checks that the job Blender died on is blamed
    /// and the rest are retried in a second launch.
    #[cfg(unix)]
    #[test]
    fn blender_crash_blames_one_job_and_retries_the_rest() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = TempDir::new("crash");
        let dir = tmp.path();
        let fake = dir.join("fake-blender");
        let script = r#"#!/bin/sh
for last; do :; done
started=$(sed -n 's/.*"started": "\(.*\)".*/\1/p' "$last" | head -n 1)
echo started > "$started"
for r in $(sed -n 's/.*"result": "\(.*\)".*/\1/p' "$last"); do
  echo '{"ok": false, "error": "fake"}' > "$r"
  if [ ! -f "$0.crashed" ]; then touch "$0.crashed"; kill -9 $$; fi
done
"#;
        fs::write(&fake, script).unwrap();
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
        let jobs: Vec<Job> = (0..3)
            .map(|i| Job {
                blend: dir.join(format!("{i}.blend")),
                category: "props".into(),
                id: format!("a{i}"),
                glb: dir.join(format!("{i}.glb")),
                result: dir.join(format!("{i}.json")),
                icon: None,
            })
            .collect();
        let mut report = Report::default();
        let log = dir.join("log");
        let results = run_jobs(
            &fake,
            &dir.join("export.py"),
            &jobs,
            dir,
            &log,
            Duration::from_secs(30),
            &mut report,
        );
        assert_eq!(report.blender_launches, 2);
        assert_eq!(results[0].as_ref().unwrap().error.as_deref(), Some("fake"));
        let blamed = results[1].as_ref().unwrap_err();
        assert!(
            blamed.contains("Blender crashed") && blamed.contains("while exporting this file"),
            "{blamed}"
        );
        assert_eq!(results[2].as_ref().unwrap().error.as_deref(), Some("fake"));
    }
}
