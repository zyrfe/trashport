//! End to end: real Blender, real fixture files. Skipped (with a message)
//! when Blender cannot be found.

use assetpipe::testutil::TempDir;
use assetpipe::{AssetReport, Meta, Options, Report, Status, glb};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

const FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/make_fixtures.py"
);

fn blender() -> Option<PathBuf> {
    match assetpipe::locate_blender(None) {
        Ok(info) => Some(info.path),
        Err(e) => {
            eprintln!("SKIPPED: end-to-end test needs Blender ({e})");
            None
        }
    }
}

/// Runs a bpy script file or expression in background Blender.
fn bpy(blender: &Path, args: &[&str]) {
    let status = Command::new(blender)
        .args(["-b", "--factory-startup", "-noaudio"])
        .args(args)
        .stdout(std::process::Stdio::null())
        .status()
        .expect("launch Blender");
    assert!(status.success(), "Blender failed: {args:?}");
}

fn asset<'a>(report: &'a Report, name: &str) -> &'a AssetReport {
    report
        .assets
        .iter()
        .find(|a| a.name() == name)
        .unwrap_or_else(|| panic!("no {name} in {report:#?}"))
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

fn close3(a: [f32; 3], b: [f32; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| close(*x, y))
}

#[test]
fn exports_fixtures_end_to_end() {
    let Some(blender) = blender() else { return };
    let tmp = TempDir::new("e2e");
    let assets = tmp.path().join("assets");
    bpy(
        &blender,
        &["--python", FIXTURES, "--", assets.to_str().unwrap()],
    );

    let mut opts = Options::new(&assets);
    opts.blender = Some(blender.clone());

    // Cold run: everything is exported in one Blender launch.
    let report = assetpipe::run(&opts).unwrap();
    assert_eq!(report.blender_launches, 1, "{report:#?}");
    assert_eq!(report.assets.len(), 4);

    let models = assets.join("models");
    let boxed = asset(&report, "props/fixture_box");
    assert_eq!(boxed.status, Status::Exported, "{boxed:#?}");
    assert!(boxed.warnings.is_empty(), "{:?}", boxed.warnings);

    let glb_path = models.join("props/fixture_box.glb");
    let json = glb::read_json(&glb_path).unwrap();
    let anims = glb::animation_names(&json);
    assert!(
        anims.contains(&"Idle".to_owned()) && anims.contains(&"Walk".to_owned()),
        "{anims:?}"
    );
    let nodes: Vec<&str> = json["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|n| n["name"].as_str())
        .collect();
    assert!(
        nodes.contains(&"socket.use"),
        "socket kept as a node: {nodes:?}"
    );
    assert!(
        !nodes.contains(&"Reference") && !nodes.contains(&"Camera") && !nodes.contains(&"Lamp"),
        "{nodes:?}"
    );
    let body = json["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["name"] == "Body")
        .unwrap();
    assert_eq!(
        body["extras"]["trashport_note"], "fixture",
        "custom properties become extras"
    );
    assert!(json["asset"]["extras"]["assetpipe"]["key"].is_string());

    let meta =
        Meta::from_ron(&fs::read_to_string(models.join("props/fixture_box.meta.ron")).unwrap())
            .unwrap();
    assert_eq!(meta.id, "fixture_box");
    assert_eq!(meta.category, "props");
    assert_eq!(meta.triangles, 12);
    assert_eq!(meta.animations, ["Idle", "Walk"]);
    // Blender (0, -0.8, 0), turned 90 degrees about Z, is Bevy (0, 0, 0.8), yaw pi/2.
    let socket = meta.sockets["use"];
    assert!(close3(socket.translation, [0.0, 0.0, 0.8]), "{socket:?}");
    assert!(close(socket.yaw, std::f32::consts::FRAC_PI_2), "{socket:?}");
    // The 1 x 1 x 2 box only; the reference slab outside Export is ignored.
    assert!(
        close3(meta.bounds.min, [-0.5, 0.0, -0.5]),
        "{:?}",
        meta.bounds
    );
    assert!(
        close3(meta.bounds.max, [0.5, 2.0, 0.5]),
        "{:?}",
        meta.bounds
    );

    let walker = asset(&report, "characters/fixture_walker");
    assert_eq!(walker.status, Status::Exported, "{walker:#?}");
    assert!(walker.warnings.is_empty(), "{:?}", walker.warnings);
    let wm = walker.meta.as_ref().unwrap();
    assert_eq!(wm.animations, ["Idle", "Walk"]);
    // Parented to the chest bone; measured in the rest pose.
    let hand = wm.sockets["hand"];
    assert!(close3(hand.translation, [0.3, 1.7, 0.0]), "{hand:?}");
    assert!(close(hand.yaw, 0.0), "{hand:?}");
    assert!(close(wm.bounds.max[1], 1.7), "{:?}", wm.bounds);
    assert!(
        !models.join("characters/fixture_walker.icon.png").exists(),
        "icons are off by default"
    );

    let broken = asset(&report, "props/fixture_no_export");
    assert!(
        matches!(&broken.status, Status::Failed { reason, cached: false } if reason.contains("no `Export` collection")),
        "{broken:#?}"
    );
    assert!(!models.join("props/fixture_no_export.glb").exists());

    let sloppy = asset(&report, "structures/fixture_sloppy");
    assert_eq!(sloppy.status, Status::Exported);
    let w = sloppy.warnings.join("\n");
    assert!(w.contains("unapplied scale"), "{w}");
    assert!(w.contains("Noise Texture"), "{w}");
    assert!(w.contains("not at floor level"), "{w}");

    // Second run: nothing changed, so Blender is not launched at all, and the
    // broken file is not retried.
    let report = assetpipe::run(&opts).unwrap();
    assert_eq!(report.blender_launches, 0, "{report:#?}");
    assert_eq!(asset(&report, "props/fixture_box").status, Status::UpToDate);
    assert_eq!(
        asset(&report, "characters/fixture_walker").status,
        Status::UpToDate
    );
    assert!(matches!(
        asset(&report, "props/fixture_no_export").status,
        Status::Failed { cached: true, .. }
    ));
    assert_eq!(
        asset(&report, "structures/fixture_sloppy").warnings.len(),
        3,
        "warnings are remembered"
    );

    // Touching a file without changing it does not re-export (content hash).
    let walker_src = assets.join("blend/characters/fixture_walker.blend");
    let file = fs::File::options().write(true).open(&walker_src).unwrap();
    file.set_modified(SystemTime::now() + Duration::from_secs(5))
        .unwrap();
    drop(file);
    let report = assetpipe::run(&opts).unwrap();
    assert_eq!(report.blender_launches, 0);
    assert_eq!(
        asset(&report, "characters/fixture_walker").status,
        Status::UpToDate
    );

    // Really change one file: move the socket and save.
    let box_src = assets.join("blend/props/fixture_box.blend");
    let edit = format!(
        "import bpy; bpy.ops.wm.open_mainfile(filepath=r'{}'); bpy.data.objects['socket.use'].location.y = -1.5; bpy.ops.wm.save_mainfile()",
        box_src.display()
    );
    bpy(&blender, &["--python-expr", &edit]);
    let glb_before = fs::read(&glb_path).unwrap();

    // --check validates the change but writes nothing.
    let mut check = opts.clone();
    check.check = true;
    let report = assetpipe::run(&check).unwrap();
    assert_eq!(report.blender_launches, 1);
    let checked = asset(&report, "props/fixture_box");
    assert_eq!(checked.status, Status::OutOfDate, "{checked:#?}");
    assert!(close(
        checked.meta.as_ref().unwrap().sockets["use"].translation[2],
        1.5
    ));
    assert_eq!(
        fs::read(&glb_path).unwrap(),
        glb_before,
        "--check must not write"
    );
    assert_eq!(
        asset(&report, "characters/fixture_walker").status,
        Status::UpToDate
    );

    // A normal run re-exports only that file.
    let report = assetpipe::run(&opts).unwrap();
    assert_eq!(report.blender_launches, 1);
    let exported: Vec<String> = report
        .assets
        .iter()
        .filter(|a| a.status == Status::Exported)
        .map(AssetReport::name)
        .collect();
    assert_eq!(exported, ["props/fixture_box"]);
    let meta =
        Meta::from_ron(&fs::read_to_string(models.join("props/fixture_box.meta.ron")).unwrap())
            .unwrap();
    assert!(
        close3(meta.sockets["use"].translation, [0.0, 0.0, 1.5]),
        "{meta:?}"
    );

    // Deleted sources take their exports with them.
    fs::remove_file(&box_src).unwrap();
    let report = assetpipe::run(&opts).unwrap();
    assert_eq!(report.blender_launches, 0);
    assert_eq!(report.removed.len(), 2, "{:?}", report.removed);
    assert!(!glb_path.exists());

    // A cleared cache is rebuilt from the keys recorded in the .glb files,
    // without launching Blender.
    fs::remove_dir_all(assets.join(".assetpipe-cache")).unwrap();
    let report = assetpipe::run(&opts).unwrap();
    assert_eq!(
        report.blender_launches, 1,
        "only the failed file is retried: {report:#?}"
    );
    assert_eq!(
        asset(&report, "characters/fixture_walker").status,
        Status::UpToDate
    );
    assert_eq!(
        asset(&report, "structures/fixture_sloppy").status,
        Status::UpToDate
    );
}

#[test]
fn renders_icons_when_asked() {
    let Some(blender) = blender() else { return };
    let tmp = TempDir::new("e2e-icons");
    let assets = tmp.path().join("assets");
    bpy(
        &blender,
        &[
            "--python",
            FIXTURES,
            "--",
            assets.to_str().unwrap(),
            "fixture_box",
            "fixture_walker",
        ],
    );

    let mut opts = Options::new(&assets);
    opts.blender = Some(blender);
    let report = assetpipe::run(&opts).unwrap();
    assert_eq!(report.failed(), 0, "{report:#?}");
    let icon = assets.join("models/props/fixture_box.icon.png");
    assert!(!icon.exists());

    // Turning icons on later renders just the missing icons; the models stay.
    opts.icons = true;
    let report = assetpipe::run(&opts).unwrap();
    assert_eq!(report.blender_launches, 1);
    assert_eq!(asset(&report, "props/fixture_box").status, Status::UpToDate);
    let png = fs::read(&icon).unwrap();
    assert_eq!(&png[1..4], b"PNG");
    let (w, h) = (
        u32::from_be_bytes(png[16..20].try_into().unwrap()),
        u32::from_be_bytes(png[20..24].try_into().unwrap()),
    );
    assert_eq!((w, h), (256, 256));
    assert!(
        !assets
            .join("models/characters/fixture_walker.icon.png")
            .exists(),
        "no icons for characters"
    );

    let report = assetpipe::run(&opts).unwrap();
    assert_eq!(report.blender_launches, 0, "icons are cached too");
}
