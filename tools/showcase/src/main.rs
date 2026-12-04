//! Offscreen model review. Both source art and scene recipes are runtime inputs.
use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

use assetpipe::{Bounds, Options};
use bevy::{
    asset::AssetMetaCheck,
    camera::{RenderTarget, ScalingMode},
    prelude::*,
    render::{
        RenderPlugin,
        pipelined_rendering::PipelinedRenderingPlugin,
        render_resource::{PollType, TextureFormat},
        renderer::RenderDevice,
        view::screenshot::{Screenshot, ScreenshotCaptured},
    },
    window::ExitCondition,
    winit::WinitPlugin,
    world_serialization::{WorldAssetRoot, WorldInstanceReady},
};
use clap::Parser;
use serde::Deserialize;

#[derive(Parser)]
#[command(about = "Export changed Blender sources and capture a PNG with Bevy")]
struct Args {
    /// Model id, source .blend path under assets/blend, or a scene .ron path.
    subject: String,
    #[arg(short, long, default_value = "target/showcase/preview.png")]
    output: PathBuf,
    #[arg(long, default_value = "assets")]
    assets: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Model {
    model: String,
    #[serde(default)]
    at: [f32; 3],
    #[serde(default)]
    yaw: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Shot {
    models: Vec<Model>,
    #[serde(default = "azimuth")]
    azimuth: f32,
    #[serde(default = "elevation")]
    elevation: f32,
}
fn azimuth() -> f32 {
    30.0
}
fn elevation() -> f32 {
    25.0
}

type Error = Box<dyn std::error::Error>;
const WIDTH: u32 = 960;
const HEIGHT: u32 = 720;

fn main() -> Result<(), Error> {
    let args = Args::parse();
    let mut shot: Shot = if args.subject.ends_with(".ron") {
        ron::from_str(&fs::read_to_string(&args.subject)?)?
    } else {
        Shot {
            models: vec![Model {
                model: args.subject,
                at: [0.; 3],
                yaw: 0.,
            }],
            azimuth: azimuth(),
            elevation: elevation(),
        }
    };
    if shot.models.is_empty()
        || !shot.azimuth.is_finite()
        || !(-89.0..=89.0).contains(&shot.elevation)
    {
        return Err(
            "a shot needs models and a finite camera angle (elevation between -89 and 89)".into(),
        );
    }
    if args.output.extension().and_then(|s| s.to_str()) != Some("png") {
        return Err("--output must name a .png file".into());
    }
    let assets = args.assets.canonicalize()?;
    let mut bounds = HashMap::new();
    for model in &mut shot.models {
        if !model.yaw.is_finite() || !model.at.iter().all(|v| v.is_finite()) {
            return Err("model coordinates and yaw must be finite".into());
        }
        if bounds.contains_key(&model.model) {
            continue;
        }
        let mut options = Options::new(&assets);
        options.only = Some(model.model.clone());
        let report = assetpipe::run(&options)?;
        let asset = report.assets.first().ok_or("model missing from export")?;
        if report.failed() > 0 {
            return Err(format!("{}: {:?}", model.model, asset.status).into());
        }
        let meta = asset.meta.as_ref().ok_or("export has no model metadata")?;
        model.model = asset.name();
        bounds.insert(model.model.clone(), meta.bounds);
    }
    if let Some(parent) = args.output.parent() {
        fs::create_dir_all(parent)?;
    }
    capture(shot, &bounds, assets, args.output)
}

#[derive(Resource, Default)]
struct Capture {
    ready: usize,
    saved: Option<Result<(), String>>,
}

fn capture(
    shot: Shot,
    bounds: &HashMap<String, Bounds>,
    assets: PathBuf,
    output: PathBuf,
) -> Result<(), Error> {
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(AssetPlugin {
                file_path: assets.to_string_lossy().into_owned(),
                meta_check: AssetMetaCheck::Never,
                ..default()
            })
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: ExitCondition::DontExit,
                ..default()
            })
            .set(RenderPlugin {
                synchronous_pipeline_compilation: true,
                ..default()
            })
            .disable::<WinitPlugin>()
            .disable::<PipelinedRenderingPlugin>(),
    )
    .init_resource::<Capture>();
    while app.plugins_state() == bevy::app::PluginsState::Adding {
        bevy::tasks::tick_global_task_pools_on_main_thread();
    }
    app.finish();
    app.cleanup();
    let world = app.world_mut();
    let mut points = Vec::new();
    let total = shot.models.len();
    for model in shot.models {
        let transform = Transform::from_translation(model.at.into())
            .with_rotation(Quat::from_rotation_y(model.yaw.to_radians()));
        let b = bounds[&model.model];
        for x in [b.min[0], b.max[0]] {
            for y in [b.min[1], b.max[1]] {
                for z in [b.min[2], b.max[2]] {
                    points.push(transform.transform_point(Vec3::new(x, y, z)));
                }
            }
        }
        let path = format!("models/{}.glb", model.model);
        let handle = world
            .resource::<AssetServer>()
            .load(GltfAssetLabel::Scene(0).from_asset(path));
        world
            .spawn((WorldAssetRoot(handle), transform))
            .observe(|_: On<WorldInstanceReady>, mut state: ResMut<Capture>| state.ready += 1);
    }
    // Fit the transformed bounds in camera space, including rotated scene instances.
    let (a, e) = (shot.azimuth.to_radians(), shot.elevation.to_radians());
    let direction = Vec3::new(a.sin() * e.cos(), e.sin(), a.cos() * e.cos());
    let rotation = Transform::IDENTITY.looking_to(-direction, Vec3::Y).rotation;
    let (mut lo, mut hi) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
    let mut floor = f32::INFINITY;
    for point in points {
        floor = floor.min(point.y);
        let p = rotation.inverse() * point;
        lo = lo.min(p);
        hi = hi.max(p);
    }
    let span = hi - lo;
    let height = (span.y.max(span.x * HEIGHT as f32 / WIDTH as f32) * 1.18).max(0.1);
    let focus = rotation * ((lo + hi) * 0.5);
    let target = world
        .resource_mut::<Assets<Image>>()
        .add(Image::new_target_texture(
            WIDTH,
            HEIGHT,
            TextureFormat::Bgra8UnormSrgb,
            None,
        ));
    world.spawn((
        Camera3d::default(),
        RenderTarget::Image(target.clone().into()),
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::FixedVertical {
                viewport_height: height,
            },
            far: span.z + height * 10. + 100.,
            ..OrthographicProjection::default_3d()
        }),
        Transform {
            translation: focus + direction * (span.z * 0.5 + height * 2.),
            rotation,
            ..default()
        },
    ));
    let sand = Color::srgb_u8(205, 160, 115);
    world.insert_resource(ClearColor(sand));
    world.insert_resource(GlobalAmbientLight {
        color: Color::srgb(0.85, 0.88, 1.),
        brightness: 900.,
        ..default()
    });
    world.spawn((
        DirectionalLight {
            color: Color::srgb(1., 0.93, 0.82),
            illuminance: 9000.,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-60., 110., 45.).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    let ground = world
        .resource_mut::<Assets<Mesh>>()
        .add(Plane3d::default().mesh().size(height * 60., height * 60.));
    let material = world.resource_mut::<Assets<StandardMaterial>>().add(sand);
    world.spawn((
        Mesh3d(ground),
        MeshMaterial3d(material),
        Transform::from_xyz(focus.x, floor - 0.002, focus.z),
    ));

    let start = Instant::now();
    let mut ready_frames = 0;
    while start.elapsed() < Duration::from_secs(180) {
        app.update();
        let world = app.world_mut();
        world
            .resource::<RenderDevice>()
            .wgpu_device()
            .poll(PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(60)),
            })?;
        let mut state = world.resource_mut::<Capture>();
        if let Some(result) = state.saved.take() {
            return result.map_err(Into::into);
        }
        if state.ready == total {
            ready_frames += 1;
            if ready_frames == 8 {
                eprintln!("Capturing {total} models to {}", output.display());
                let path = output.clone();
                world.spawn(Screenshot::image(target.clone())).observe(
                    move |shot: On<ScreenshotCaptured>, mut state: ResMut<Capture>| {
                        state.saved = Some(
                            shot.image
                                .clone()
                                .try_into_dynamic()
                                .map_err(|e| e.to_string())
                                .and_then(|img| {
                                    img.into_rgb8().save(&path).map_err(|e| e.to_string())
                                }),
                        );
                    },
                );
            }
        }
    }
    Err(format!(
        "capture timed out ({} of {total} model instances ready)",
        app.world().resource::<Capture>().ready
    )
    .into())
}
