//! `cargo run -p assetpipe -- [options]`: export changed .blend files.

use assetpipe::{Options, Report, Status};
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "\
Exports assets/blend/<category>/<id>.blend to assets/models/<category>/<id>.glb
plus a <id>.meta.ron sidecar. Only changed files are exported.

Usage: cargo run -p assetpipe -- [options]

Options:
  --force               export everything, ignoring the cache
  --only <category/id>  export just this asset, e.g. props/drink_cabinet
  --check               validate without writing anything; exits 1 if any
                        asset failed or is out of date
  --blender <path>      Blender executable (default: $BLENDER, then PATH,
                        then the standard install locations)
  --assets <dir>        assets directory (default: the workspace's assets/)
  --icons / --no-icons  render <id>.icon.png for props, structures and ships
                        (default: off, or on when TRASHPORT_ASSET_ICONS=1)
  -q, --quiet           print only problems and the summary
  -h, --help            show this help

Environment:
  BLENDER                    Blender executable
  TRASHPORT_ASSETS_DIR       assets directory
  TRASHPORT_ASSET_ICONS=1    render icons
  TRASHPORT_BLENDER_TIMEOUT  seconds Blender may spend per asset (default 300)
  TRASHPORT_SKIP_ASSETS=1    makes the game's build script skip the pipeline

Exit status: 0 when every asset is exported or up to date, 1 when any failed
(or, with --check, is out of date), 2 for usage errors.";

struct Args {
    opts: Options,
    quiet: bool,
}

fn parse_args() -> Result<Option<Args>, String> {
    let mut args = env::args_os().skip(1);
    let mut assets: Option<PathBuf> = None;
    let mut blender = None;
    let mut only = None;
    let (mut force, mut check, mut quiet) = (false, false, false);
    let mut icons = env::var("TRASHPORT_ASSET_ICONS")
        .is_ok_and(|v| matches!(v.trim(), "1" | "true" | "yes" | "on"));
    while let Some(arg) = args.next() {
        let arg = arg
            .to_str()
            .ok_or("arguments must be valid UTF-8")?
            .to_owned();
        let (name, inline) = match arg.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n.to_owned(), Some(v.to_owned())),
            _ => (arg.clone(), None),
        };
        let mut value = |what: &str| -> Result<PathBuf, String> {
            if let Some(v) = &inline {
                return Ok(PathBuf::from(v));
            }
            args.next()
                .map(PathBuf::from)
                .ok_or_else(|| format!("{name} needs {what}"))
        };
        match name.as_str() {
            "-h" | "--help" => return Ok(None),
            "--force" => force = true,
            "--check" => check = true,
            "--icons" => icons = true,
            "--no-icons" => icons = false,
            "-q" | "--quiet" => quiet = true,
            "--only" => only = Some(value("<category/id>")?.to_string_lossy().into_owned()),
            "--blender" => blender = Some(value("a path")?),
            "--assets" => assets = Some(value("a directory")?),
            other => return Err(format!("unknown option `{other}`")),
        }
    }
    let assets = assets
        .or_else(|| {
            env::var_os("TRASHPORT_ASSETS_DIR")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        })
        .or_else(|| {
            env::current_dir()
                .ok()
                .and_then(|d| assetpipe::locate_assets_dir(&d))
        })
        .or_else(|| assetpipe::locate_assets_dir(&PathBuf::from(env!("CARGO_MANIFEST_DIR"))))
        .ok_or("could not find the assets directory; pass --assets <dir>")?;
    let mut opts = Options::new(assets);
    opts.blender = blender;
    opts.force = force;
    opts.only = only;
    opts.check = check;
    opts.icons = icons;
    opts.verbose = !quiet;
    Ok(Some(Args { opts, quiet }))
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(Some(args)) => args,
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("assetpipe: {e}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    if !args.quiet {
        let mode = if args.opts.check {
            " (check only, nothing is written)"
        } else {
            ""
        };
        println!("assetpipe: {}{mode}", args.opts.assets_dir.display());
    }
    match assetpipe::run(&args.opts) {
        Ok(report) => {
            print_report(&report, args.quiet, args.opts.check);
            let out_of_date = args.opts.check && report.count(|s| *s == Status::OutOfDate) > 0;
            if report.failed() > 0 || out_of_date {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(e) => {
            eprintln!("assetpipe: {e}");
            ExitCode::from(2)
        }
    }
}

fn print_report(report: &Report, quiet: bool, check: bool) {
    // When Blender is used, `run` has already said which one (on stderr).
    if !quiet
        && report.blender.is_none()
        && report.blender_error.is_none()
        && !report.assets.is_empty()
    {
        println!("Blender not needed: nothing changed");
    }
    let width = report
        .assets
        .iter()
        .map(|a| a.name().len())
        .max()
        .unwrap_or(0);
    for asset in &report.assets {
        let (label, detail) = match &asset.status {
            Status::Exported => ("exported", stats(asset)),
            Status::UpToDate => ("up to date", String::new()),
            Status::OutOfDate => (
                "out of date",
                format!("{}  (changed, not written)", stats(asset)),
            ),
            Status::Failed {
                reason,
                cached: true,
            } => (
                "failed",
                format!("{reason}  (unchanged since the last attempt)"),
            ),
            Status::Failed { reason, .. } => ("failed", reason.clone()),
        };
        let interesting = !matches!(asset.status, Status::UpToDate) || !asset.warnings.is_empty();
        if quiet && !matches!(asset.status, Status::Failed { .. }) && asset.warnings.is_empty() {
            continue;
        }
        if interesting || !quiet {
            let line = format!("  {label:<11} {:<width$}  {detail}", asset.name());
            println!("{}", line.trim_end());
        }
        for w in &asset.warnings {
            println!("      warning: {w}");
        }
    }
    for path in &report.removed {
        println!("  {:<11} {}", "removed", path.display());
    }
    for note in &report.notes {
        println!("note: {note}");
    }
    if let Some(log) = &report.log
        && report.count(|s| matches!(s, Status::Failed { cached: false, .. })) > 0
    {
        println!("Blender log: {}", log.display());
    }
    let verb = if check { "checked" } else { "done" };
    println!("{verb}: {}", report.summary());
}

fn stats(asset: &assetpipe::AssetReport) -> String {
    let Some(meta) = &asset.meta else {
        return String::new();
    };
    let n =
        |count: usize, word: &str| format!("{count} {word}{}", if count == 1 { "" } else { "s" });
    format!(
        "{} tris, {}, {}",
        meta.triangles,
        n(meta.sockets.len(), "socket"),
        n(meta.animations.len(), "animation")
    )
}
