//! Finding Blender and running the export script in it.

use serde::{Deserialize, Serialize};
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant, UNIX_EPOCH};

/// The oldest Blender the export script supports (it needs slotted actions).
pub const MIN_VERSION: (u32, u32) = (4, 4);

/// A Blender executable we are going to use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlenderInfo {
    pub path: PathBuf,
    /// For example "5.2.2 LTS".
    pub version: String,
    /// How it was found: "--blender", "BLENDER", "PATH" or "default location".
    pub found_via: String,
}

/// Where to look, in order. `explicit` comes from `--blender`.
pub fn candidates(explicit: Option<&Path>) -> Vec<(PathBuf, &'static str)> {
    if let Some(path) = explicit {
        return vec![(normalize_explicit(path), "--blender")];
    }
    if let Some(value) = env::var_os("BLENDER").filter(|v| !v.is_empty()) {
        return vec![(normalize_explicit(Path::new(&value)), "BLENDER")];
    }
    let mut list: Vec<(PathBuf, &'static str)> = Vec::new();
    for path in path_candidates(env::var_os("PATH")) {
        list.push((path, "PATH"));
    }
    for path in default_locations() {
        list.push((path, "default location"));
    }
    list
}

/// Accepts the app bundle or install folder as well as the executable.
fn normalize_explicit(path: &Path) -> PathBuf {
    if path.is_dir() {
        let mac = path.join("Contents/MacOS/Blender");
        if mac.is_file() {
            return mac;
        }
        let exe = path.join(exe_name());
        if exe.is_file() {
            return exe;
        }
    }
    path.to_path_buf()
}

fn exe_name() -> &'static str {
    if cfg!(windows) {
        "blender.exe"
    } else {
        "blender"
    }
}

fn path_candidates(path_var: Option<OsString>) -> Vec<PathBuf> {
    let Some(path_var) = path_var else {
        return Vec::new();
    };
    env::split_paths(&path_var)
        .filter(|d| !d.as_os_str().is_empty())
        .map(|d| d.join(exe_name()))
        .collect()
}

/// Standard install locations for this platform.
pub fn default_locations() -> Vec<PathBuf> {
    let mut list = Vec::new();
    let home = env::var_os("HOME").map(PathBuf::from);
    if cfg!(target_os = "macos") {
        list.push(PathBuf::from(
            "/Applications/Blender.app/Contents/MacOS/Blender",
        ));
        if let Some(home) = &home {
            list.push(home.join("Applications/Blender.app/Contents/MacOS/Blender"));
        }
    }
    if cfg!(windows) {
        let mut roots: Vec<PathBuf> = ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"]
            .iter()
            .filter_map(|v| env::var_os(v).map(PathBuf::from))
            .collect();
        roots.push(PathBuf::from(r"C:\Program Files"));
        roots.dedup();
        for root in &roots {
            // "Blender Foundation\Blender 5.2\blender.exe"; newest first.
            list.extend(versioned_installs(
                &root.join("Blender Foundation"),
                "blender.exe",
            ));
        }
        if let Some(local) = env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            list.extend(versioned_installs(
                &local.join(r"Programs\Blender Foundation"),
                "blender.exe",
            ));
        }
        for root in &roots {
            list.push(root.join(r"Steam\steamapps\common\Blender\blender.exe"));
        }
    }
    if cfg!(all(unix, not(target_os = "macos"))) {
        for p in [
            "/usr/bin/blender",
            "/usr/local/bin/blender",
            "/snap/bin/blender",
            "/var/lib/flatpak/exports/bin/org.blender.Blender",
            "/opt/blender/blender",
        ] {
            list.push(PathBuf::from(p));
        }
        if let Some(home) = &home {
            list.push(home.join(".local/share/flatpak/exports/bin/org.blender.Blender"));
            list.push(home.join(".local/bin/blender"));
        }
        list.extend(versioned_installs(Path::new("/opt"), "blender"));
        if let Some(home) = &home {
            list.extend(versioned_installs(&home.join("Applications"), "blender"));
        }
    }
    list
}

/// `<root>/Blender*/<exe>` for every versioned install folder, newest first.
fn versioned_installs(root: &Path, exe: &str) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut found: Vec<(Vec<u32>, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if !name.starts_with("blender") {
                return None;
            }
            let path = e.path().join(exe);
            path.is_file().then(|| (version_numbers(&name), path))
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found.into_iter().map(|(_, p)| p).collect()
}

/// The numbers in "blender 5.2" or "blender-4.4.3-linux-x64": [5, 2] or [4, 4, 3].
fn version_numbers(text: &str) -> Vec<u32> {
    text.split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse().ok())
        .collect()
}

/// Parses the first line of `blender --version`: "Blender 5.2.2 LTS".
pub fn parse_version(output: &str) -> Option<(String, (u32, u32))> {
    let line = output
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with("Blender "))?;
    let version = line.strip_prefix("Blender ")?.trim().to_owned();
    let mut nums = version
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty());
    let major = nums.next()?.parse().ok()?;
    let minor = nums.next()?.parse().ok()?;
    Some((version, (major, minor)))
}

/// Remembers the version of a Blender binary, keyed on its size and mtime,
/// so we do not launch Blender just to ask.
#[derive(Debug, Serialize, Deserialize)]
struct VersionMemo {
    path: PathBuf,
    size: u64,
    mtime: (u64, u32),
    version: String,
}

fn binary_stamp(path: &Path) -> Option<(u64, (u64, u32))> {
    let md = fs::metadata(path).ok()?;
    let t = md.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some((md.len(), (t.as_secs(), t.subsec_nanos())))
}

/// Finds Blender and its version. `memo_file` caches the version.
pub fn find(explicit: Option<&Path>, memo_file: Option<&Path>) -> Result<BlenderInfo, String> {
    let list = candidates(explicit);
    let explicit_source = list
        .first()
        .map(|(_, via)| *via)
        .filter(|via| *via == "--blender" || *via == "BLENDER");
    let mut tried = Vec::new();
    for (path, via) in list {
        if !path.is_file() {
            tried.push(path);
            continue;
        }
        return match version_of(&path, memo_file) {
            Ok(version) => Ok(BlenderInfo {
                path,
                version,
                found_via: via.to_owned(),
            }),
            Err(e) => Err(format!(
                "{} (from {via}) is not a working Blender: {e}",
                path.display()
            )),
        };
    }
    if let Some(via) = explicit_source {
        let shown = tried
            .first()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        return Err(format!(
            "Blender not found: {via} points to {shown}, which does not exist"
        ));
    }
    Err(format!(
        "Blender not found (looked on PATH and in {} standard locations); install Blender or set BLENDER to its executable",
        default_locations().len()
    ))
}

fn version_of(path: &Path, memo_file: Option<&Path>) -> Result<String, String> {
    let stamp = binary_stamp(path);
    if let (Some(memo_file), Some((size, mtime))) = (memo_file, stamp)
        && let Ok(text) = fs::read_to_string(memo_file)
        && let Ok(memo) = serde_json::from_str::<VersionMemo>(&text)
        && memo.path == path
        && memo.size == size
        && memo.mtime == mtime
    {
        return Ok(memo.version);
    }
    let mut cmd = Command::new(path);
    cmd.arg("--version").stdin(Stdio::null());
    hide_console(&mut cmd);
    let output = run_with_timeout(cmd, Duration::from_secs(60))?;
    let text = String::from_utf8_lossy(&output);
    let (version, _) = parse_version(&text)
        .ok_or_else(|| "`--version` did not print a Blender version".to_owned())?;
    if let (Some(memo_file), Some((size, mtime))) = (memo_file, stamp) {
        let memo = VersionMemo {
            path: path.to_path_buf(),
            size,
            mtime,
            version: version.clone(),
        };
        if let Ok(text) = serde_json::to_string(&memo) {
            let _ = crate::write_atomic(memo_file, text.as_bytes());
        }
    }
    Ok(version)
}

/// Runs a command, capturing stdout, killing it after `timeout`.
fn run_with_timeout(mut cmd: Command, timeout: Duration) -> Result<Vec<u8>, String> {
    let tmp = env::temp_dir().join(format!(
        "assetpipe-version-{}-{}",
        std::process::id(),
        nanos()
    ));
    let file = fs::File::create(&tmp).map_err(|e| e.to_string())?;
    cmd.stdout(file).stderr(Stdio::null());
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let status = wait_with_timeout(&mut child, timeout).map_err(|e| e.to_string());
    let out = fs::read(&tmp).unwrap_or_default();
    let _ = fs::remove_file(&tmp);
    match status? {
        Some(_) => Ok(out),
        None => Err(format!("timed out after {} s", timeout.as_secs())),
    }
}

fn nanos() -> u128 {
    std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

/// Waits for `child`, killing it after `timeout`. `None` means it timed out.
fn wait_with_timeout(
    child: &mut std::process::Child,
    timeout: Duration,
) -> io::Result<Option<ExitStatus>> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(windows)]
fn hide_console(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn hide_console(_cmd: &mut Command) {}

/// How a Blender batch ended.
#[derive(Debug)]
pub enum BatchEnd {
    Exited(ExitStatus),
    TimedOut(Duration),
}

impl BatchEnd {
    pub fn describe(&self) -> String {
        match self {
            BatchEnd::TimedOut(t) => format!("Blender timed out after {} s", t.as_secs()),
            BatchEnd::Exited(status) => match status.code() {
                Some(0) => "Blender exited early".to_owned(),
                Some(code) => format!("Blender exited with status {code}"),
                None => format!("Blender crashed ({status})"),
            },
        }
    }
}

/// Runs `script` in background Blender with `jobs_file`, appending all output
/// to `log`.
pub fn run_batch(
    blender: &Path,
    script: &Path,
    jobs_file: &Path,
    log: &Path,
    timeout: Duration,
) -> io::Result<BatchEnd> {
    let log_file = fs::OpenOptions::new().create(true).append(true).open(log)?;
    let mut cmd = Command::new(blender);
    cmd.args([
        "-b",
        "--factory-startup",
        "--disable-autoexec",
        "-noaudio",
        "--offline-mode",
    ])
    .args(["--python-exit-code", "3", "--python"])
    .arg(script)
    .arg("--")
    .arg(jobs_file)
    .stdin(Stdio::null())
    .stdout(log_file.try_clone()?)
    .stderr(log_file)
    // Keep the user's Python setup out of Blender's bundled Python.
    .env_remove("PYTHONPATH")
    .env_remove("PYTHONHOME")
    .env("PYTHONNOUSERSITE", "1")
    .env("PYTHONDONTWRITEBYTECODE", "1");
    hide_console(&mut cmd);
    let mut child = cmd.spawn()?;
    Ok(match wait_with_timeout(&mut child, timeout)? {
        Some(status) => BatchEnd::Exited(status),
        None => BatchEnd::TimedOut(timeout),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_version_output() {
        let out = "Blender 5.2.2 LTS\n\tbuild date: 2026-09-15\n";
        assert_eq!(parse_version(out), Some(("5.2.2 LTS".to_owned(), (5, 2))));
        assert_eq!(
            parse_version("Blender 4.4.0\n"),
            Some(("4.4.0".to_owned(), (4, 4)))
        );
        assert_eq!(
            parse_version("Read prefs\nBlender 4.2.1 LTS (hash abc)\n")
                .unwrap()
                .1,
            (4, 2)
        );
        assert_eq!(parse_version("not blender"), None);
    }

    #[test]
    fn versioned_folders_sort_newest_first() {
        assert!(version_numbers("blender 5.10") > version_numbers("blender 5.2"));
        assert!(
            version_numbers("blender-4.4.3-linux-x64") > version_numbers("blender-4.4.0-linux-x64")
        );
        assert_eq!(version_numbers("blender 5.2"), [5, 2]);
    }

    #[test]
    fn path_search_builds_candidates() {
        let dirs = env::join_paths([PathBuf::from("/a"), PathBuf::from("/b/c")]).unwrap();
        let found = path_candidates(Some(dirs));
        assert_eq!(
            found,
            [
                PathBuf::from("/a").join(exe_name()),
                PathBuf::from("/b/c").join(exe_name())
            ]
        );
        assert!(path_candidates(None).is_empty());
    }

    #[test]
    fn explicit_path_wins_and_reports_clearly_when_missing() {
        let bogus = Path::new("/definitely/not/here/blender");
        let list = candidates(Some(bogus));
        assert_eq!(list, [(bogus.to_path_buf(), "--blender")]);
        let err = find(Some(bogus), None).unwrap_err();
        assert!(
            err.contains("--blender points to /definitely/not/here/blender"),
            "{err}"
        );
    }

    #[test]
    fn default_locations_cover_this_platform() {
        let list = default_locations();
        if cfg!(target_os = "macos") {
            assert_eq!(
                list[0],
                PathBuf::from("/Applications/Blender.app/Contents/MacOS/Blender")
            );
        }
        if cfg!(all(unix, not(target_os = "macos"))) {
            assert!(list.contains(&PathBuf::from("/usr/bin/blender")));
        }
    }
}
