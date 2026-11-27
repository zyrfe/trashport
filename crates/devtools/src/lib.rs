//! Developer flags for verification runs:
//!
//! - `--screenshot <path.png>` saves a screenshot once the scene has settled:
//!   connected, the demo (if any) sent and replicated, models loaded, and
//!   nothing changing for a moment.
//! - `--exit-after <seconds>` quits cleanly, after the screenshot if one was asked for.
//! - `--demo` sends a short scripted build from this client, through the
//!   normal command path, so screenshots show something.
//! - `--level <n>` starts the view on a level.
//!
//! The demo is plain [`BuildCommand`]s; extend [`demo_commands`] to show off
//! new content.

use std::path::PathBuf;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
use bevy_replicon::prelude::ClientState;
use camera::{CameraSettings, FocusCamera};
use grid::{ChunkChanged, Grid, Layer};
use net::LocalPlayer;
use protocol::build::{BuildCommand, PlacedObject};
use protocol::coords::{Level, Rotation, TilePos, TileRect, Vertex, WallRun};
use protocol::defs::GameData;
use protocol::players::Player;
use protocol::site::Site;
use view::ModelScene;

#[derive(Clone, Debug, Default)]
pub struct DevToolsPlugin {
    pub screenshot: Option<PathBuf>,
    pub exit_after: Option<f32>,
    pub demo: bool,
    pub level: Option<Level>,
}

impl Plugin for DevToolsPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(DevSettings(self.clone()))
            .init_resource::<DevState>()
            .add_systems(Startup, configure)
            .add_systems(
                Update,
                (
                    note_changes,
                    initial_level,
                    run_demo,
                    take_screenshot,
                    exit_when_done,
                )
                    .chain(),
            );
    }
}

#[derive(Resource)]
struct DevSettings(DevToolsPlugin);

#[derive(Resource, Default)]
struct DevState {
    connected_at: Option<f32>,
    last_change: f32,
    demo_sent: bool,
    level_set: bool,
    screenshot: Shot,
}

#[derive(Default, PartialEq, Eq)]
enum Shot {
    #[default]
    Waiting,
    Capturing,
    Saved,
}

fn configure(settings: Res<DevSettings>, mut camera: ResMut<CameraSettings>) {
    // A cursor resting on a screen edge must not drift the camera mid-capture.
    if settings.0.screenshot.is_some() {
        camera.edge_pan = false;
    }
}

fn now(time: &Time<Real>) -> f32 {
    time.elapsed_secs()
}

fn note_changes(
    time: Res<Time<Real>>,
    state_now: Option<Res<State<ClientState>>>,
    mut changed: MessageReader<ChunkChanged>,
    objects: Query<(), Added<PlacedObject>>,
    mut state: ResMut<DevState>,
) {
    let t = now(&time);
    let connected = state_now.is_some_and(|s| *s.get() == ClientState::Connected);
    if connected && state.connected_at.is_none() {
        state.connected_at = Some(t);
    }
    if changed.read().count() > 0 || !objects.is_empty() {
        state.last_change = t;
    }
}

fn initial_level(
    settings: Res<DevSettings>,
    site: Option<Res<Site>>,
    mut state: ResMut<DevState>,
    mut focus: MessageWriter<FocusCamera>,
) {
    if state.level_set || site.is_none() {
        return;
    }
    state.level_set = true;
    if let Some(level) = settings.0.level {
        focus.write(FocusCamera {
            level: Some(level),
            instant: true,
            ..default()
        });
    }
}

fn run_demo(
    settings: Res<DevSettings>,
    local: Res<LocalPlayer>,
    site: Option<Res<Site>>,
    data: Res<GameData>,
    mut state: ResMut<DevState>,
    mut send: MessageWriter<BuildCommand>,
    mut focus: MessageWriter<FocusCamera>,
) {
    if !settings.0.demo || state.demo_sent || local.entity.is_none() {
        return;
    }
    let Some(site) = site else { return };
    state.demo_sent = true;
    let commands = demo_commands(&data);
    info!("demo: sending {} build commands", commands.len());
    for command in commands {
        send.write(command);
    }
    // Low and close enough to catch the horizon, the haze and the mesas.
    focus.write(FocusCamera {
        focus: Some(Vec2::new(site.start_focus.0, site.start_focus.1 - 2.0)),
        level: Some(settings.0.level.unwrap_or(1)),
        distance: Some(78.0),
        yaw: Some(0.65),
        pitch: Some(13f32.to_radians()),
        instant: true,
    });
}

/// A small truck stop: a walled shop on the ground with a walled room above
/// it, a café patch, and a landing pad with lights, pump and tank.
pub fn demo_commands(data: &GameData) -> Vec<BuildCommand> {
    let floor = |id: &str| data.floor_id(id).unwrap_or_default();
    let wall = |id: &str| data.wall_id(id).unwrap_or_default();
    let rect = |x0, z0, x1, z1, level| {
        TileRect::from_corners(TilePos::new(x0, z0, level), TilePos::new(x1, z1, level))
    };
    let run = |x0, z0, x1, z1, level| {
        WallRun::between(Vertex::new(x0, z0, level), Vertex::new(x1, z1, level))
    };
    let place = |def: &str, x, z, level, turns| BuildCommand::PlaceObject {
        def: def.into(),
        origin: TilePos::new(x, z, level),
        rotation: Rotation::quarter_turns(turns),
    };
    let mut commands = vec![
        // Ground floor: the shop and a café patch beside it.
        BuildCommand::PlaceFloor {
            rect: rect(70, 74, 81, 85, 0),
            floor: floor("concrete"),
        },
        BuildCommand::PlaceFloor {
            rect: rect(82, 74, 88, 89, 0),
            floor: floor("tiles"),
        },
        // Upstairs, over part of the shop.
        BuildCommand::PlaceFloor {
            rect: rect(72, 76, 80, 84, 1),
            floor: floor("metal"),
        },
    ];
    let shop = wall("corrugated");
    for r in [
        run(70, 74, 82, 74, 0),
        run(70, 86, 82, 86, 0),
        run(70, 74, 70, 86, 0),
        // East wall with a doorway at z 79..81.
        run(82, 74, 82, 79, 0),
        run(82, 81, 82, 86, 0),
        // A partition for a back room.
        run(76, 74, 76, 78, 0),
    ] {
        commands.push(BuildCommand::PlaceWalls { run: r, wall: shop });
    }
    let upstairs = wall("plaster");
    for r in [
        run(72, 76, 81, 76, 1),
        run(72, 85, 81, 85, 1),
        run(72, 76, 72, 85, 1),
        run(81, 76, 81, 80, 1),
        run(81, 82, 81, 85, 1),
    ] {
        commands.push(BuildCommand::PlaceWalls {
            run: r,
            wall: upstairs,
        });
    }
    commands.extend([
        place("drink_cabinet", 77, 74, 0, 0),
        place("drink_cabinet", 78, 74, 0, 0),
        place("food_cabinet", 79, 74, 0, 0),
        place("trash_bin", 81, 85, 0, 2),
        place("bench", 73, 82, 0, 0),
        place("bench", 84, 84, 0, 2),
        place("trash_bin", 83, 88, 0, 0),
        place("drink_cabinet", 73, 77, 1, 0),
        place("food_cabinet", 76, 77, 1, 0),
        place("trash_bin", 80, 84, 1, 3),
        // The landing pad, its corner lights, and fuel.
        place("landing_pad", 93, 74, 0, 0),
        place("pad_light", 93, 74, 0, 0),
        place("pad_light", 104, 74, 0, 0),
        place("pad_light", 93, 85, 0, 0),
        place("pad_light", 104, 85, 0, 0),
        place("fuel_pump", 91, 79, 0, 1),
        place("fuel_tank", 90, 88, 0, 0),
    ]);
    commands
}

fn take_screenshot(
    mut commands: Commands,
    time: Res<Time<Real>>,
    settings: Res<DevSettings>,
    asset_server: Res<AssetServer>,
    models: Query<&ModelScene>,
    grid: Res<Grid>,
    objects: Query<(), With<PlacedObject>>,
    players: Query<(), With<Player>>,
    mut state: ResMut<DevState>,
) {
    let Some(path) = &settings.0.screenshot else {
        return;
    };
    if state.screenshot != Shot::Waiting {
        return;
    }
    let t = now(&time);
    let models_loaded = models
        .iter()
        .all(|model| asset_server.is_loaded_with_dependencies(&model.0));
    let settled = state.connected_at.is_some_and(|at| t - at > 2.0)
        && (!settings.0.demo || state.demo_sent)
        && t - state.last_change > 1.5
        && models_loaded;
    let deadline = settings.0.exit_after.is_some_and(|limit| t > limit - 1.5);
    if !settled && !deadline {
        return;
    }
    if !settled {
        warn!("taking the screenshot before the scene settled");
    }
    info!(
        "world: {} chunks, {} floor tiles, {} walls, {} objects, {} players",
        grid.chunks().count(),
        grid.count(Layer::Floor),
        grid.count(Layer::WallNorth) + grid.count(Layer::WallWest),
        objects.iter().count(),
        players.iter().count()
    );
    state.screenshot = Shot::Capturing;
    let path = path.clone();
    let shown = path.display().to_string();
    commands
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(path))
        .observe(
            move |_: On<ScreenshotCaptured>, mut state: ResMut<DevState>| {
                info!("screenshot saved to {shown}");
                state.screenshot = Shot::Saved;
            },
        );
}

fn exit_when_done(
    time: Res<Time<Real>>,
    settings: Res<DevSettings>,
    state: Res<DevState>,
    mut exit: MessageWriter<AppExit>,
    mut sent: Local<bool>,
) {
    let Some(limit) = settings.0.exit_after else {
        return;
    };
    let t = now(&time);
    let waiting_for_shot = settings.0.screenshot.is_some() && state.screenshot != Shot::Saved;
    // Give a late screenshot a few seconds, but never hang.
    if !*sent && t >= limit && (!waiting_for_shot || t >= limit + 5.0) {
        info!("exiting after {t:.1}s");
        *sent = true;
        exit.write(AppExit::Success);
    }
}
