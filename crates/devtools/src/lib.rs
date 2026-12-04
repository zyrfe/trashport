//! Developer flags for verification runs:
//!
//! - `--screenshot <path.png>` saves a screenshot once the scene has settled:
//!   connected, the demo (if any) sent and replicated, models loaded, and
//!   nothing changing for a moment.
//! - `--screenshot-at <t1,t2,..>` takes one screenshot at each of these
//!   times (seconds after start, once settled) instead, saved as
//!   `<path stem>-<t>.png`.
//! - `--exit-after <seconds>` quits cleanly, after the screenshots if any.
//! - `--demo` builds a small truck stop from this client, through the
//!   normal command path, so ships and crew start arriving with no input.
//! - `--demo-puppets` (host only) adds a fake ship cycling through its
//!   phases and fake crew walking a loop with changing thoughts, on the
//!   server, using the real protocol components. See [`puppets`].
//! - `--level <n>` starts the view on a level.
//! - `--speed <1|2|3>` asks for a game speed once connected.
//! - `--focus <x,z>` and `--zoom <metres>` aim the camera.
//! - `--select <what>` opens the inspector on the first `cabinet`, `drink`,
//!   `food`, `tank`, `pump`, `pad`, `ship` or `peon` (or object id) to exist.
//!   A comma list selects one per `--screenshot-at` time, in order.
//!   Targets also include `staff`, `janitor`, `technician`, `bin`,
//!   `full-bin`, `broken`, `unreachable`, `overpriced`, `nest`, `stairs`
//!   and `locker`. A target is held:
//!   if it goes away (a crew member boards), another match is picked.
//! - `--ledger` opens the ledger (`--ledger-period <today|yesterday|all>`
//!   picks the period), `--staff` the staff panel, `--overlay` turns the
//!   cleanliness overlay on, and `--low-walls` starts with low walls.
//! - `--demo-mess` (host only) fast-forwards the mess on the server once the
//!   demo stands: grime, litter, a full bin, a broken cabinet and a found
//!   nest. See [`mess`]. With `--demo`, the server also lifts the research
//!   build locks and grants the demo [`mess::DEMO_GRANT`] (dev only).
//! - `--pitch <degrees>` and `--yaw <radians>` turn the camera, and
//!   `--follow` keeps it on the `--select` target.
//! - `--tool <select|floor|wall|objects|rooms|bulldoze>` picks a build
//!   tool, `--object <id>` the object it places, and `--cursor <x,z>` pins
//!   the cursor to a tile, so the placement ghost can be captured. With
//!   `--tool rooms`, `--room-type <id>` picks the room type, `--drag <x,z>`
//!   holds a drag from the cursor tile to that tile (the designation
//!   preview), and `--bay <side>` turns the bay option on with that side
//!   open.
//! - `--demo-promenade` (host only) builds a promenade instead of the truck
//!   stop: see [`promenade`]. Its server lifts the research locks, grants
//!   [`mess::PROMENADE_GRANT`] and lets passenger ships come early, all
//!   dev-only and logged.
//! - `--research`, `--port-panel` and `--rooms` open those panels;
//!   `--select room`, `room:<type>` and `room:broken` select a room, and
//!   `clerk`, `cook`, `passenger`, `eating`, `sitting`, `toilet`,
//!   `serving` and `queuing` select peons.
//! - `--offscreen` renders into an image and screenshots that, so captures
//!   work with the screen locked; `--fps` logs the frame time and what
//!   peons are doing; `--demo-crowd <n>` adds `n` puppet passengers;
//!   `--celebrate <t>` shows the next class's moment locally (a stand-in);
//!   `--designate kind@x0,z0,x1,z1` sends one designation once connected.
//!   The game tells macOS it is busy, so App Nap does not freeze it (and
//!   its server) while the window is hidden.
//! - `--guide-step <id>` puts that step of the guide in focus, whatever its
//!   state, so its pointer can be captured; `--intro` holds the scenario's
//!   introduction open (also for the demos, which otherwise skip it and the
//!   guide); `--guide-standin` shows a made-up guide and introduction on
//!   this client only, for when the server has none ([`guide_standin`]).
//!   `--no-intro` leaves the introduction out of a capture and
//!   `--guide-collapsed` starts the guide folded to one line.
//!   `--guide-fix <what,..>` sends the fixes a player would, through the
//!   real commands, a few seconds after connecting, so the server finishes
//!   guide steps for screenshots of their toasts: `tank` (auto-restock on
//!   and restock now for every fuel slot), `drinks` (every drink at its
//!   fair price), `janitor` and `technician` (hire one), `rubble`
//!   (bulldoze every heap), `wall` (wall up every side a room's checklist
//!   says needs one) and `open` (turn the sign). `--guide-skip <id>`
//!   skips one step the same way the card's Skip button does.

pub mod demo;
pub mod guide_standin;
pub mod mess;
pub mod promenade;
pub mod puppets;

use std::path::{Path, PathBuf};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
use bevy_replicon::prelude::ClientState;
use buildtools::{ActiveTool, Selection, Tool};
use camera::{CameraSettings, CursorOnPlane, FocusCamera};
use grid::{ChunkChanged, Grid, Layer};
use net::LocalPlayer;
use protocol::build::{BuildCommand, PlacedObject};
use protocol::clock::{GameSpeed, SetSpeed};
use protocol::coords::Level;
use protocol::defs::{GameData, ObjectKind};
use protocol::economy::{GoodKind, Stock, Wallet};
use protocol::feedback::CommandRejected;
use protocol::peons::{Peon, PeonMotion};
use protocol::players::Player;
use protocol::ships::{Ship, ShipPhase};
use protocol::site::Site;
use ui::LedgerOpen;
use view::ModelScene;

pub use demo::{demo_commands, demo_cost, demo_staff};
pub use mess::{DemoServerPlugin, MessPlugin, PromenadeServerPlugin};
pub use puppets::{DevServer, DevServerModes, PuppetsPlugin};

#[derive(Clone, Debug, Default)]
pub struct DevToolsPlugin {
    pub screenshot: Option<PathBuf>,
    /// Times in seconds to take screenshots at, instead of one when settled.
    pub screenshot_at: Vec<f32>,
    pub exit_after: Option<f32>,
    pub demo: bool,
    pub level: Option<Level>,
    pub speed: Option<GameSpeed>,
    /// Camera focus in tiles `(x, z)`.
    pub focus: Option<Vec2>,
    /// Camera distance in metres.
    pub zoom: Option<f32>,
    /// What to select once it exists.
    pub select: Option<String>,
    pub ledger: bool,
    /// Open the staff panel.
    pub staff: bool,
    /// Turn the cleanliness overlay on.
    pub overlay: bool,
    /// Camera pitch in degrees above the horizon.
    pub pitch: Option<f32>,
    /// Camera yaw in radians.
    pub yaw: Option<f32>,
    /// Keep the camera on the `--select` target as it moves.
    pub follow: bool,
    /// Which period the ledger shows.
    pub ledger_period: Option<ui::LedgerPeriodChoice>,
    /// Start with low walls (V).
    pub low_walls: bool,
    /// Build tool to start with.
    pub tool: Option<Tool>,
    /// Object for the object tool.
    pub object: Option<String>,
    /// A fake cursor position on the floor, in tiles `(x, z)`.
    pub cursor: Option<Vec2>,
    /// Render the main camera, UI included, into an image and take
    /// screenshots from it, so captures work while the screen is locked or
    /// the window is hidden.
    pub offscreen: bool,
    /// Build the promenade instead of the truck stop (`--demo-promenade`).
    pub promenade: bool,
    /// Open the research panel.
    pub research: bool,
    /// Open the port panel.
    pub port: bool,
    /// Open the rooms list.
    pub rooms: bool,
    /// The room type the room tool designates.
    pub room_type: Option<String>,
    /// With `--cursor`, hold a room tool drag from the cursor tile to this
    /// tile, `(x, z)`, to capture the designation preview.
    pub drag: Option<Vec2>,
    /// Turn the room tool's bay option on, with this side as the front.
    pub bay: Option<protocol::rooms::Side>,
    /// Log the frame time every two seconds.
    pub fps: bool,
    /// A stand-in for screenshots: at this many seconds, show the moment
    /// for reaching the next class on this client only, as if the server
    /// had announced it. Nothing changes in the game.
    pub celebrate: Option<f32>,
    /// Send one room designation through the real command once connected:
    /// for checking that a joiner's rooms reach the host.
    pub designate: Option<(String, protocol::coords::TileRect)>,
    /// Scroll the open research, port or rooms panel down this many pixels,
    /// to capture what is below the fold.
    pub scroll: Option<f32>,
    /// Put this guide step in focus, for screenshots of its pointer.
    pub guide_step: Option<String>,
    /// Hold the scenario's introduction open.
    pub intro: bool,
    /// Show a made-up guide on this client only.
    pub guide_standin: bool,
    /// Skip the guide and its introduction: the dev demos build their own
    /// port and the guide's goals would not fit it.
    pub skip_guide: bool,
    /// Leave the introduction out.
    pub no_intro: bool,
    /// Start with the guide folded to one line.
    pub guide_collapsed: bool,
    /// Fixes to send through the real commands: `tank`, `drinks`,
    /// `janitor`, `technician`.
    pub guide_fix: Vec<String>,
    /// Skip this guide step through the real command, five seconds after
    /// connecting: for checking a joiner's skip reaches the host.
    pub guide_skip: Option<String>,
}

impl Plugin for DevToolsPlugin {
    fn build(&self, app: &mut App) {
        if self.fps
            && !app.is_plugin_added::<bevy::diagnostic::FrameTimeDiagnosticsPlugin>()
        {
            app.add_plugins(bevy::diagnostic::FrameTimeDiagnosticsPlugin::default());
        }
        if self.guide_standin {
            app.add_plugins(guide_standin::GuideStandinPlugin);
        }
        app.insert_resource(DevSettings(self.clone()))
            .init_resource::<DevState>()
            .add_systems(Startup, configure)
            .add_systems(
                Update,
                (
                    note_changes,
                    initial_level,
                    run_demo,
                    run_promenade_rooms,
                    apply_speed,
                    select_target,
                    take_screenshot,
                    exit_when_done,
                )
                    .chain(),
            )
            .init_resource::<Offscreen>()
            // Before the first frame renders: meshes specialised for the
            // window's view are not redrawn for a new one.
            .add_systems(PostStartup, render_offscreen)
            .add_systems(
                Update,
                (
                    render_offscreen,
                    log_frame_time,
                    fake_celebration,
                    send_designation,
                    scroll_panels,
                    skip_guide_for_demos,
                    send_guide_fixes,
                    send_guide_skip,
                ),
            )
            .add_systems(
                Update,
                fake_cursor
                    .after(camera::CameraSystems)
                    .before(buildtools::BuildToolSystems),
            );
    }
}

/// Parses `--speed`: 0 (pause), 1, 2 or 3.
pub fn parse_speed(value: &str) -> Result<GameSpeed, String> {
    match value.trim() {
        "0" | "pause" | "paused" => Ok(GameSpeed::Paused),
        "1" => Ok(GameSpeed::Normal),
        "2" => Ok(GameSpeed::Fast),
        "3" => Ok(GameSpeed::Fastest),
        other => Err(format!("speed must be 0, 1, 2 or 3, not `{other}`")),
    }
}

/// Parses `--focus x,z`.
pub fn parse_focus(value: &str) -> Result<Vec2, String> {
    let mut parts = value.split(',').map(|p| p.trim().parse::<f32>());
    match (parts.next(), parts.next(), parts.next()) {
        (Some(Ok(x)), Some(Ok(z)), None) => Ok(Vec2::new(x, z)),
        _ => Err(format!("focus must be `x,z` in tiles, not `{value}`")),
    }
}

/// Parses `--tool`.
pub fn parse_tool(value: &str) -> Result<Tool, String> {
    Tool::ALL
        .into_iter()
        .find(|tool| tool.label().eq_ignore_ascii_case(value.trim()))
        .ok_or_else(|| {
            format!("tool must be select, floor, wall, objects, rooms, queue or bulldoze, not `{value}`")
        })
}

/// Parses `--bay`: the open front's side.
pub fn parse_side(value: &str) -> Result<protocol::rooms::Side, String> {
    protocol::rooms::Side::ALL
        .into_iter()
        .find(|side| side.label().eq_ignore_ascii_case(value.trim()))
        .ok_or_else(|| format!("side must be north, east, south or west, not `{value}`"))
}

/// Parses `--designate kind@x0,z0,x1,z1`.
pub fn parse_designate(value: &str) -> Result<(String, protocol::coords::TileRect), String> {
    let bad = || format!("designate must be `kind@x0,z0,x1,z1`, not `{value}`");
    let (kind, rect) = value.split_once('@').ok_or_else(bad)?;
    let n: Vec<i32> = rect
        .split(',')
        .map(|p| p.trim().parse::<i32>())
        .collect::<Result<_, _>>()
        .map_err(|_| bad())?;
    let [x0, z0, x1, z1] = n[..] else {
        return Err(bad());
    };
    Ok((
        kind.trim().to_owned(),
        protocol::coords::TileRect::from_corners(
            protocol::coords::TilePos::new(x0, z0, 0),
            protocol::coords::TilePos::new(x1, z1, 0),
        ),
    ))
}

/// Parses `--ledger-period`.
pub fn parse_ledger_period(value: &str) -> Result<ui::LedgerPeriodChoice, String> {
    match value.trim() {
        "today" => Ok(ui::LedgerPeriodChoice::Today),
        "yesterday" => Ok(ui::LedgerPeriodChoice::Yesterday),
        "all" | "all-time" => Ok(ui::LedgerPeriodChoice::AllTime),
        other => Err(format!(
            "ledger period must be today, yesterday or all, not `{other}`"
        )),
    }
}

/// Parses `--screenshot-at t1,t2,...`.
pub fn parse_times(value: &str) -> Result<Vec<f32>, String> {
    value
        .split(',')
        .map(|p| {
            p.trim()
                .parse::<f32>()
                .map_err(|_| format!("times must be seconds like `20,35.5`, not `{value}`"))
        })
        .collect()
}

#[derive(Resource)]
struct DevSettings(DevToolsPlugin);

#[derive(Resource, Default)]
struct DevState {
    connected_at: Option<f32>,
    last_change: f32,
    demo_sent: bool,
    /// When the demo was sent, to hire its staff a moment later.
    demo_sent_at: Option<f32>,
    staff_sent: bool,
    /// The promenade's rooms have been designated.
    rooms_sent: bool,
    rooms_sent_at: Option<f32>,
    /// Clerks and cooks have been given rooms.
    assigned: bool,
    level_set: bool,
    speed_sent: bool,
    selected: bool,
    /// Which of a comma list of `--select` targets is current.
    select_index: usize,
    /// Screenshots saved so far.
    shots_saved: usize,
    capturing: bool,
}

fn configure(
    settings: Res<DevSettings>,
    mut camera: ResMut<CameraSettings>,
    mut ledger: ResMut<LedgerOpen>,
    mut staff: ResMut<ui::StaffPanelState>,
    mut overlay: ResMut<view::surface::TileOverlay>,
    mut period: ResMut<ui::LedgerPeriodChoice>,
    mut walls: ResMut<view::WallDisplay>,
    mut active: ResMut<ActiveTool>,
    mut room_tool: ResMut<buildtools::RoomTool>,
    mut panels: (
        ResMut<ui::ResearchPanelState>,
        ResMut<ui::PortPanelState>,
        ResMut<ui::RoomsListState>,
    ),
    mut guide: (ResMut<ui::guide::GuideUi>, ResMut<ui::intro::IntroState>),
) {
    guide.0.forced_focus = settings.0.guide_step.clone();
    guide.0.collapsed = settings.0.guide_collapsed;
    guide.1.hold = settings.0.intro;
    guide.1.suppressed = settings.0.skip_guide || settings.0.no_intro;
    if settings.0.research {
        panels.0.open = true;
    }
    if settings.0.port {
        panels.1.open = true;
    }
    if settings.0.rooms {
        panels.2.open = true;
    }
    if let Some(kind) = &settings.0.room_type {
        room_tool.kind = Some(kind.clone());
    }
    if let Some(front) = settings.0.bay {
        room_tool.bay = true;
        room_tool.front = front;
    }
    if let Some(choice) = settings.0.ledger_period {
        *period = choice;
    }
    if settings.0.low_walls {
        walls.low = true;
    }
    if settings.0.staff {
        staff.open = true;
    }
    if settings.0.overlay {
        overlay.channel = Some(view::surface::OverlayChannel::Cleanliness);
    }
    if let Some(tool) = settings.0.tool {
        active.tool = tool;
    }
    if let Some(object) = &settings.0.object {
        active.object = Some(object.clone());
    }
    // A cursor resting on a screen edge must not drift the camera mid-capture.
    if settings.0.screenshot.is_some() {
        camera.edge_pan = false;
    }
    if settings.0.ledger {
        ledger.0 = true;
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
    mut rejections: MessageReader<CommandRejected>,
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
    for rejection in rejections.read() {
        warn!("server refused a command: {}", rejection.reason);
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
    let s = &settings.0;
    if s.level.is_some()
        || s.focus.is_some()
        || s.zoom.is_some()
        || s.pitch.is_some()
        || s.yaw.is_some()
    {
        focus.write(FocusCamera {
            level: s.level,
            focus: s.focus,
            distance: s.zoom,
            pitch: s.pitch.map(f32::to_radians),
            yaw: s.yaw,
            instant: true,
        });
    }
}

fn run_demo(
    settings: Res<DevSettings>,
    time: Res<Time<Real>>,
    local: Res<LocalPlayer>,
    site: Option<Res<Site>>,
    data: Res<GameData>,
    wallet: Option<Res<Wallet>>,
    mut state: ResMut<DevState>,
    mut send: MessageWriter<BuildCommand>,
    mut hire: MessageWriter<protocol::peons::StaffCommand>,
    mut focus: MessageWriter<FocusCamera>,
) {
    if !settings.0.demo || local.entity.is_none() || site.is_none() {
        return;
    }
    // Staff are hired through the real command once the demo stands. The
    // promenade's are hired by `run_promenade_rooms` once its rooms exist.
    if state.demo_sent {
        if !settings.0.promenade
            && !state.staff_sent
            && state.demo_sent_at.is_some_and(|at| now(&time) - at > 1.5)
        {
            state.staff_sent = true;
            let staff = demo_staff();
            info!("demo: hiring {} staff", staff.len());
            for command in staff {
                hire.write(command);
            }
        }
        return;
    }
    state.demo_sent = true;
    state.demo_sent_at = Some(now(&time));
    let s = &settings.0;
    let (commands, cost, home) = if s.promenade {
        (
            promenade::promenade_build(&data),
            promenade::promenade_cost(&data),
            promenade::PROMENADE_FOCUS,
        )
    } else {
        (demo_commands(&data), demo_cost(&data), demo::DEMO_FOCUS)
    };
    info!(
        "demo: sending {} build commands, the whole build costing {} (wallet {})",
        commands.len(),
        cost,
        wallet.map_or("unknown".into(), |w| w.balance.to_string())
    );
    for command in commands {
        send.write(command);
    }
    let (distance, yaw, pitch) = if s.promenade {
        (44.0, 0.5, 44.0)
    } else {
        (42.0, 0.55, 36.0)
    };
    focus.write(FocusCamera {
        focus: Some(s.focus.unwrap_or(Vec2::new(home.0, home.1))),
        level: Some(s.level.unwrap_or(0)),
        distance: Some(s.zoom.unwrap_or(distance)),
        yaw: Some(s.yaw.unwrap_or(yaw)),
        pitch: Some(s.pitch.unwrap_or(pitch).to_radians()),
        instant: true,
    });
}

/// The promenade's rooms, once their floor is down; then its staff; then
/// any clerk or cook still without a room is given one that needs them.
fn run_promenade_rooms(
    settings: Res<DevSettings>,
    time: Res<Time<Real>>,
    grid: Res<Grid>,
    data: Res<GameData>,
    roster: Option<Res<protocol::peons::StaffRoster>>,
    rooms: Query<(&protocol::rooms::Room, Option<&protocol::rooms::RoomStatus>)>,
    mut state: ResMut<DevState>,
    mut send_rooms: MessageWriter<protocol::rooms::RoomCommand>,
    mut send_staff: MessageWriter<protocol::peons::StaffCommand>,
    mut send_research: MessageWriter<protocol::research::ResearchCommand>,
    research: Option<Res<protocol::research::ResearchState>>,
) {
    if !settings.0.promenade || !state.demo_sent {
        return;
    }
    let t = now(&time);
    if !state.rooms_sent {
        let floored = promenade::bays()
            .iter()
            .all(|bay| bay.rect.tiles().all(|tile| grid.has_floor(tile)));
        let waited = state.demo_sent_at.is_some_and(|at| t - at > 6.0);
        if !floored && !waited {
            return;
        }
        state.rooms_sent = true;
        state.rooms_sent_at = Some(t);
        let commands = promenade::promenade_rooms();
        info!("demo-promenade: designating {} rooms", commands.len());
        for command in commands {
            send_rooms.write(command);
        }
        return;
    }
    if !state.staff_sent && state.rooms_sent_at.is_some_and(|at| t - at > 1.5) {
        state.staff_sent = true;
        let staff = promenade::promenade_staff();
        info!("demo-promenade: hiring {} staff", staff.len());
        for command in staff {
            send_staff.write(command);
        }
        // Research: the first project that can be started, and two queued.
        if let Some(research) = research {
            let available: Vec<String> = data
                .research
                .projects
                .iter()
                .filter(|p| {
                    matches!(
                        research.status_of(&p.id),
                        Some(protocol::research::ProjectStatus::Available)
                    )
                })
                .map(|p| p.id.clone())
                .collect();
            info!("demo-promenade: researching {:?}", available.first());
            for (i, id) in available.iter().take(3).enumerate() {
                send_research.write(if i == 0 {
                    protocol::research::ResearchCommand::SetActive(Some(id.clone()))
                } else {
                    protocol::research::ResearchCommand::Enqueue(id.clone())
                });
            }
        }
        return;
    }
    // Give unassigned clerks and cooks a room of a type that needs their role.
    if state.assigned || !state.rooms_sent_at.is_some_and(|at| t - at > 5.0) {
        return;
    }
    let Some(roster) = roster else { return };
    state.assigned = true;
    let mut taken: Vec<protocol::rooms::RoomId> =
        roster.staff.iter().filter_map(|m| m.room).collect();
    for member in roster.staff.iter().filter(|m| m.role.works_in_rooms() && m.room.is_none()) {
        let wanted = rooms.iter().find(|(room, _)| {
            data.room_type(&room.kind)
                .and_then(|def| def.staff.as_ref())
                .is_some_and(|need| need.role == member.role.id())
                && !taken.contains(&room.id)
        });
        if let Some((room, _)) = wanted {
            info!("demo-promenade: assigning {} to {}", member.name, room.name);
            taken.push(room.id);
            send_staff.write(protocol::peons::StaffCommand::Assign {
                staff: member.id,
                room: room.id,
            });
        }
    }
    let working = rooms.iter().filter(|(_, s)| s.is_some_and(|s| s.working)).count();
    info!("demo-promenade: {working} of {} rooms working so far", rooms.iter().count());
}

fn apply_speed(
    settings: Res<DevSettings>,
    local: Res<LocalPlayer>,
    mut state: ResMut<DevState>,
    mut send: MessageWriter<SetSpeed>,
) {
    let Some(speed) = settings.0.speed else {
        return;
    };
    if state.speed_sent || local.entity.is_none() {
        return;
    }
    state.speed_sent = true;
    info!("asking for game speed {}", speed.label());
    send.write(SetSpeed(speed));
}

/// Whether an entity matches a `--select` target, and where it is.
#[derive(SystemParam)]
struct SelectTargets<'w, 's> {
    data: Res<'w, GameData>,
    unreachable: Res<'w, view::reach::Unreachable>,
    objects: Query<
        'w,
        's,
        (
            Entity,
            &'static PlacedObject,
            Option<&'static Stock>,
            Option<&'static protocol::grime::Bin>,
            Has<protocol::wear::OutOfOrder>,
        ),
    >,
    ships: Query<'w, 's, (Entity, &'static Ship)>,
    peons: Query<
        'w,
        's,
        (
            Entity,
            &'static Peon,
            &'static PeonMotion,
            Option<&'static protocol::peons::PeonStatus>,
        ),
    >,
    nests: Query<'w, 's, (Entity, &'static protocol::pests::Nest)>,
    rooms: Query<
        'w,
        's,
        (
            Entity,
            &'static protocol::rooms::Room,
            &'static protocol::rooms::RoomShape,
            Option<&'static protocol::rooms::RoomStatus>,
        ),
    >,
}

impl SelectTargets<'_, '_> {
    /// Every match for `what`, best first, with where it is.
    fn matches(&self, what: &str, late: bool) -> Vec<(Entity, Vec3)> {
        let data = &self.data;
        let fuel = |stock: Option<&Stock>| {
            stock.is_some_and(|stock| {
                stock.slots.iter().any(|slot| {
                    data.good(&slot.good)
                        .is_some_and(|good| good.kind == GoodKind::Fuel)
                })
            })
        };
        let kind_of = |object: &PlacedObject| data.object(&object.def).map(|def| def.kind);
        let staff_role = |peon: &Peon| match peon.role {
            protocol::peons::PeonRole::Staff { role } => Some(role),
            _ => None,
        };
        match what {
            "ship" => {
                let mut list: Vec<_> = self.ships.iter().collect();
                list.sort_by_key(|(entity, ship)| (ship.phase != ShipPhase::Docked, *entity));
                list.into_iter()
                    .filter(|(_, ship)| {
                        ship.phase == ShipPhase::Docked
                            || (late && ship.phase != ShipPhase::Inbound)
                    })
                    .map(|(entity, ship)| (entity, ship.berth))
                    .collect()
            }
            "inbound" => self
                .ships
                .iter()
                .filter(|(_, ship)| ship.phase == ShipPhase::Inbound)
                .map(|(entity, ship)| (entity, ship.berth))
                .collect(),
            room if room == "room" || room.starts_with("room:") => {
                let kind = room.strip_prefix("room:");
                let mut list: Vec<_> = self
                    .rooms
                    .iter()
                    .filter(|(_, info, _, status)| match kind {
                        None => true,
                        Some("broken") => status.is_some_and(|s| !s.working),
                        Some(kind) => info.kind == kind,
                    })
                    .collect();
                list.sort_by_key(|(_, info, ..)| info.id);
                list.into_iter()
                    .map(|(entity, info, shape, _)| {
                        let b = shape.bounds;
                        let at = Vec3::new(
                            (b.min_x + b.max_x + 1) as f32 * 0.5,
                            protocol::coords::level_floor_y(info.level),
                            (b.min_z + b.max_z + 1) as f32 * 0.5,
                        );
                        (entity, at)
                    })
                    .collect()
            }
            "peon" | "staff" | "janitor" | "technician" | "crew" | "clerk" | "cook"
            | "researcher" | "passenger" | "eating" | "sitting" | "toilet" | "serving" | "queuing" => {
                use protocol::jobs::StaffRole;
                use protocol::peons::Activity;
                let doing = |status: Option<&protocol::peons::PeonStatus>, activity| {
                    status.is_some_and(|s| s.activity == activity)
                };
                let mut list: Vec<_> = self
                    .peons
                    .iter()
                    .filter(|(_, peon, _, status)| match what {
                        "staff" => staff_role(peon).is_some(),
                        "janitor" => staff_role(peon) == Some(StaffRole::Janitor),
                        "technician" => staff_role(peon) == Some(StaffRole::Technician),
                        "clerk" => staff_role(peon) == Some(StaffRole::Clerk),
                        "cook" => staff_role(peon) == Some(StaffRole::Cook),
                        "researcher" => staff_role(peon) == Some(StaffRole::Researcher),
                        "crew" => matches!(peon.role, protocol::peons::PeonRole::Crew { .. }),
                        "passenger" => {
                            matches!(peon.role, protocol::peons::PeonRole::Passenger { .. })
                        }
                        "eating" => doing(*status, Activity::Eating),
                        "sitting" => doing(*status, Activity::Sitting),
                        "toilet" => doing(*status, Activity::UsingToilet),
                        "serving" => doing(*status, Activity::Serving),
                        "queuing" => doing(*status, Activity::Queuing),
                        _ => true,
                    })
                    .collect();
                // Prefer staff, who stay, then crew not about to board.
                list.sort_by_key(|(entity, peon, _, status)| {
                    let boarding = status.is_some_and(|s| {
                        s.activity == protocol::peons::Activity::Boarding
                    });
                    (staff_role(peon).is_none(), boarding, *entity)
                });
                list.into_iter()
                    .map(|(entity, _, motion, _)| (entity, motion.pos))
                    .collect()
            }
            "nest" => {
                let mut list: Vec<_> = self
                    .nests
                    .iter()
                    .filter(|(_, nest)| nest.discovered)
                    .collect();
                list.sort_by_key(|(_, nest)| nest.tile);
                list.into_iter()
                    .map(|(entity, nest)| (entity, nest.tile.center()))
                    .collect()
            }
            _ => {
                let mut objects: Vec<_> = self.objects.iter().collect();
                objects.sort_by_key(|(_, object, ..)| object.origin);
                objects
                    .into_iter()
                    .filter(|(entity, object, stock, bin, broken)| match what {
                        "cabinet" => {
                            stock.is_some_and(|s| !s.slots.is_empty()) && !fuel(*stock)
                        }
                        "drink" => object.def == "drink_cabinet",
                        "food" => object.def == "food_cabinet",
                        "tank" => fuel(*stock),
                        "pump" => kind_of(object) == Some(ObjectKind::FuelPump),
                        "pad" => kind_of(object) == Some(ObjectKind::LandingPad),
                        "bin" => bin.is_some(),
                        "full-bin" => bin.is_some_and(|b| b.is_full()),
                        "broken" => *broken,
                        "unreachable" => self.unreachable.contains(*entity),
                        "overpriced" => stock.is_some_and(|stock| {
                            stock.slots.iter().any(|slot| {
                                data.good(&slot.good)
                                    .is_some_and(|good| slot.price > good.fair_price)
                            })
                        }),
                        "stairs" => kind_of(object) == Some(ObjectKind::Stairs),
                        "locker" => kind_of(object) == Some(ObjectKind::StaffLocker),
                        id => object.def == id,
                    })
                    .map(|(entity, object, ..)| (entity, object.center()))
                    .collect()
            }
        }
    }
}

/// Selects the first thing matching `--select` once it exists and holds it:
/// every frame it checks the selection still matches, and if it went away
/// (a crew member boarded, a bin was emptied) picks the next match. Points
/// the camera at it the first time unless `--focus` was given.
fn select_target(
    settings: Res<DevSettings>,
    time: Res<Time<Real>>,
    targets: SelectTargets,
    mut selection: ResMut<Selection>,
    mut state: ResMut<DevState>,
    mut focus: MessageWriter<FocusCamera>,
    mut aimed: Local<Option<usize>>,
) {
    let Some(list) = settings.0.select.as_deref() else {
        return;
    };
    // With more screenshots than targets, the last target carries on.
    let targets_listed: Vec<&str> = list.split(',').map(str::trim).collect();
    let Some(what) = targets_listed
        .get(state.select_index.min(targets_listed.len().saturating_sub(1)))
        .copied()
    else {
        return;
    };
    let t = now(&time);
    // Late in the run, settle for any ship rather than a docked one.
    let late = settings.0.exit_after.is_some_and(|limit| t > limit - 8.0);
    let matches = targets.matches(what, late);
    let held = selection
        .entity
        .and_then(|entity| matches.iter().find(|(e, _)| *e == entity));
    if let Some(&(_, at)) = held {
        state.selected = true;
        // `--follow` keeps the camera on it.
        if settings.0.follow {
            focus.write(FocusCamera {
                focus: Some(Vec2::new(at.x, at.z)),
                level: settings.0.level.or(Some(((at.y + 0.05) / protocol::coords::LEVEL_HEIGHT).floor().max(0.0) as u8)),
                ..default()
            });
        }
        return;
    }
    let Some(&(entity, at)) = matches.first() else {
        // Nothing yet: keep looking, and do not report a selection.
        state.selected = false;
        return;
    };
    info!("selecting {what}: {entity}");
    selection.entity = Some(entity);
    state.selected = true;
    if settings.0.focus.is_none() && *aimed != Some(state.select_index) {
        *aimed = Some(state.select_index);
        focus.write(FocusCamera {
            focus: Some(Vec2::new(at.x - 3.0, at.z)),
            distance: Some(settings.0.zoom.unwrap_or(30.0)),
            level: settings.0.level.or(Some(((at.y + 0.05) / protocol::coords::LEVEL_HEIGHT).floor().max(0.0) as u8)),
            instant: true,
            ..default()
        });
    }
}

/// Pins the cursor to a tile, after the camera has projected the real one.
/// With `--drag`, the cursor sits at the drag's end and a room tool drag
/// is held from the `--cursor` tile, so the designation preview shows.
fn fake_cursor(
    settings: Res<DevSettings>,
    active: Res<ActiveTool>,
    mut gesture: ResMut<buildtools::Gesture>,
    mut cursor: ResMut<CursorOnPlane>,
) {
    let Some(start) = settings.0.cursor else { return };
    let at = settings.0.drag.unwrap_or(start);
    if settings.0.drag.is_some() && active.tool == Tool::Rooms {
        let tile = protocol::coords::TilePos::new(
            start.x.floor() as i32,
            start.y.floor() as i32,
            cursor.level,
        );
        let held = buildtools::Gesture::Room { start: tile };
        if *gesture != held {
            *gesture = held;
        }
    }
    let point = Vec3::new(at.x, protocol::coords::level_floor_y(cursor.level), at.y);
    let eye = point + Vec3::new(20.0, 30.0, 20.0);
    cursor.point = Some(point);
    cursor.ray = Dir3::new(point - eye).ok().map(|dir| Ray3d::new(eye, dir));
}

/// With `--fps`, logs the average frame time and rate every two seconds,
/// with how many peons and character rigs there are.
fn log_frame_time(
    settings: Res<DevSettings>,
    time: Res<Time<Real>>,
    diagnostics: Option<Res<bevy::diagnostic::DiagnosticsStore>>,
    peons: Query<(), With<Peon>>,
    rigs: Query<&view::CharacterRig>,
    doing: Query<(&protocol::peons::PeonStatus, Has<protocol::peons::Occupying>)>,
    mut last: Local<f32>,
) {
    if !settings.0.fps {
        return;
    }
    let t = now(&time);
    if t - *last < 2.0 {
        return;
    }
    *last = t;
    let Some(diagnostics) = diagnostics else { return };
    let ms = diagnostics
        .get(&bevy::diagnostic::FrameTimeDiagnosticsPlugin::FRAME_TIME)
        .and_then(|d| d.average());
    let fps = diagnostics
        .get(&bevy::diagnostic::FrameTimeDiagnosticsPlugin::FPS)
        .and_then(|d| d.average());
    let linked = rigs.iter().filter(|rig| rig.is_linked()).count();


    let mut activities: std::collections::BTreeMap<&str, usize> = Default::default();
    let mut seated = 0;
    for (status, occupying) in &doing {
        *activities.entry(status.activity.label()).or_default() += 1;
        seated += occupying as usize;
    }
    info!(
        "frame time {:.2} ms ({:.1} fps) at {t:.1}s with {} peons, {linked} animated rigs, {seated} on sockets, {activities:?}",
        ms.unwrap_or(0.0),
        fps.unwrap_or(0.0),
        peons.iter().count()
    );
}

/// `--celebrate <t>`: a local stand-in for the class-reached moment, for
/// screenshots when the simulation will not get there in a short run. It
/// only writes the message the server would send on this client.
fn fake_celebration(
    settings: Res<DevSettings>,
    time: Res<Time<Real>>,
    data: Res<GameData>,
    profile: Option<Res<protocol::profile::PortProfile>>,
    mut send: MessageWriter<protocol::profile::ClassReached>,
    mut done: Local<bool>,
) {
    let Some(at) = settings.0.celebrate else { return };
    if *done || now(&time) < at {
        return;
    }
    *done = true;
    let current = profile.map_or(protocol::profile::ClassRank::FIRST, |p| p.class);
    let next = current.next();
    let Some(class) = data.profile.class(next) else { return };
    warn!(
        "celebrate: showing the {} moment on this client only (dev stand-in, the server did not promote the port)",
        class.name
    );
    send.write(protocol::profile::ClassReached {
        class: next,
        name: class.name.clone(),
        grant: class.rewards.grant,
        traffic_tier: class.rewards.traffic_tier,
    });
}

/// `--designate`: one designation through the real command, a few seconds
/// after connecting.
fn send_designation(
    settings: Res<DevSettings>,
    state: Res<DevState>,
    time: Res<Time<Real>>,
    mut send: MessageWriter<protocol::rooms::RoomCommand>,
    mut done: Local<bool>,
) {
    let Some((kind, rect)) = &settings.0.designate else {
        return;
    };
    if *done || !state.connected_at.is_some_and(|at| now(&time) - at > 4.0) {
        return;
    }
    *done = true;
    info!("designate: asking for a {kind} over {rect:?}");
    send.write(protocol::rooms::RoomCommand::Designate {
        rect: *rect,
        kind: kind.clone(),
        name: None,
    });
}

/// The dev demos build their own port on an empty lot: the guide, if the
/// server has one, is skipped once through the real command, and its card
/// stays hidden (`--intro` and `--guide-step` keep it, for screenshots).
fn skip_guide_for_demos(
    settings: Res<DevSettings>,
    view: Option<Res<ui::guide::GuideView>>,
    mut actions: MessageWriter<ui::guide::GuideAction>,
    mut done: Local<bool>,
) {
    let s = &settings.0;
    if *done || !s.skip_guide || s.intro || s.guide_step.is_some() || s.guide_standin {
        return;
    }
    let Some(view) = view else { return };
    *done = true;
    if !view.dismissed && !view.chapters.is_empty() {
        info!("demo: skipping the guide");
        actions.write(ui::guide::GuideAction::SkipGuide);
    }
}

/// `--guide-fix`: what a player would do about the starting problems, sent
/// through the real commands once, four seconds after connecting.
fn send_guide_fixes(
    settings: Res<DevSettings>,
    state: Res<DevState>,
    time: Res<Time<Real>>,
    data: Res<GameData>,
    stocks: Query<(&PlacedObject, &Stock)>,
    placed: Query<&PlacedObject>,
    rooms: Query<(&protocol::rooms::RoomShape, &protocol::rooms::RoomStatus)>,
    mut economy: MessageWriter<protocol::economy::EconomyCommand>,
    mut staff: MessageWriter<protocol::peons::StaffCommand>,
    mut build: MessageWriter<protocol::build::BuildCommand>,
    mut done: Local<bool>,
) {
    use protocol::economy::EconomyCommand;
    if *done
        || settings.0.guide_fix.is_empty()
        || !state.connected_at.is_some_and(|at| now(&time) - at > 4.0)
        || stocks.is_empty()
    {
        return;
    }
    *done = true;
    let kind_of = |good: &str| data.good(good).map(|g| g.kind);
    for fix in &settings.0.guide_fix {
        info!("guide-fix: {fix}");
        match fix.as_str() {
            "tank" | "drinks" => {
                for (object, stock) in &stocks {
                    for (slot, item) in stock.slots.iter().enumerate() {
                        match (fix.as_str(), kind_of(&item.good)) {
                            ("tank", Some(GoodKind::Fuel)) => {
                                economy.write(EconomyCommand::SetAutoRestock {
                                    object: object.origin,
                                    slot,
                                    enabled: true,
                                });
                                economy.write(EconomyCommand::RestockNow {
                                    object: object.origin,
                                    slot,
                                    units: None,
                                });
                            }
                            ("drinks", Some(GoodKind::Drink)) => {
                                if let Some(good) = data.good(&item.good)
                                    && item.price > good.fair_price
                                {
                                    economy.write(EconomyCommand::SetPrice {
                                        object: object.origin,
                                        slot,
                                        price: good.fair_price,
                                    });
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            "janitor" => {
                staff.write(protocol::peons::StaffCommand::Hire {
                    role: protocol::jobs::StaffRole::Janitor,
                });
            }
            "technician" => {
                staff.write(protocol::peons::StaffCommand::Hire {
                    role: protocol::jobs::StaffRole::Technician,
                });
            }
            "rubble" => {
                for object in &placed {
                    if object.def == "rubble" {
                        build.write(protocol::build::BuildCommand::RemoveObject {
                            tile: object.origin,
                        });
                    }
                }
            }
            "open" => {
                economy.write(EconomyCommand::SetOpen { open: true });
            }
            "wall" => {
                use protocol::coords::{Vertex, WallRun};
                use protocol::rooms::{RoomProblem, Side};
                let Some(wall) = data.walls.iter().position(|w| !w.passable) else {
                    continue;
                };
                let wall = protocol::build::WallId(wall as u8 + 1);
                for (shape, status) in &rooms {
                    for problem in &status.problems {
                        let (RoomProblem::NeedsWall { side, .. }
                        | RoomProblem::EntranceTooWide { side, .. }) = problem
                        else {
                            continue;
                        };
                        let b = shape.bounds;
                        let (x0, z0, x1, z1) = (b.min_x, b.min_z, b.max_x + 1, b.max_z + 1);
                        let (a, z) = match side {
                            Side::North => ((x0, z0), (x1, z0)),
                            Side::South => ((x0, z1), (x1, z1)),
                            Side::West => ((x0, z0), (x0, z1)),
                            Side::East => ((x1, z0), (x1, z1)),
                        };
                        build.write(protocol::build::BuildCommand::PlaceWalls {
                            run: WallRun::between(
                                Vertex::new(a.0, a.1, b.level),
                                Vertex::new(z.0, z.1, b.level),
                            ),
                            wall,
                        });
                    }
                }
            }
            other => warn!("guide-fix: nothing known as `{other}`"),
        }
    }
}

/// `--guide-skip <id>`: skips one step through the same action the card's
/// Skip button sends, once the guide has arrived.
fn send_guide_skip(
    settings: Res<DevSettings>,
    state: Res<DevState>,
    time: Res<Time<Real>>,
    view: Option<Res<ui::guide::GuideView>>,
    mut actions: MessageWriter<ui::guide::GuideAction>,
    mut done: Local<bool>,
) {
    let Some(id) = &settings.0.guide_skip else { return };
    if *done || view.is_none() || !state.connected_at.is_some_and(|at| now(&time) - at > 5.0) {
        return;
    }
    *done = true;
    info!("guide-skip: skipping {id}");
    actions.write(ui::guide::GuideAction::SkipStep(id.clone()));
}

/// `--scroll <px>`: scrolls every scrollable panel that is showing.
fn scroll_panels(
    settings: Res<DevSettings>,
    mut panels: Query<(&Node, &mut ScrollPosition)>,
) {
    let Some(by) = settings.0.scroll else { return };
    for (node, mut scroll) in &mut panels {
        if node.display != Display::None && node.overflow.y == OverflowAxis::Scroll {
            let wanted = Vec2::new(0.0, by);
            if scroll.0 != wanted {
                scroll.0 = wanted;
            }
        }
    }
}

/// The image the camera renders into with `--offscreen`.
#[derive(Resource, Default)]
struct Offscreen(Option<Handle<Image>>);

/// With `--offscreen`, points the orbit camera at an image the size of the
/// window, and makes it the UI's camera, once both exist.
fn render_offscreen(
    mut commands: Commands,
    settings: Res<DevSettings>,
    window: Option<Single<&Window, With<bevy::window::PrimaryWindow>>>,
    cameras: Query<Entity, With<camera::OrbitCamera>>,
    mut images: ResMut<Assets<Image>>,
    mut offscreen: ResMut<Offscreen>,
) {
    if !settings.0.offscreen || offscreen.0.is_some() {
        return;
    }
    let (Some(window), Ok(camera)) = (window, cameras.single()) else {
        return;
    };
    let (w, h) = (window.physical_width().max(64), window.physical_height().max(64));
    let image = Image::new_target_texture(
        w,
        h,
        bevy::render::render_resource::TextureFormat::Bgra8UnormSrgb,
        None,
    );
    let handle = images.add(image);
    commands.entity(camera).insert((
        bevy::camera::RenderTarget::Image(bevy::camera::ImageRenderTarget {
            handle: handle.clone(),
            scale_factor: window.scale_factor(),
        }),
        bevy::ui::IsDefaultUiCamera,
    ));
    info!("offscreen: rendering into a {w}x{h} image for screenshots");
    offscreen.0 = Some(handle);
}

fn shot_path(base: &Path, at: f32) -> PathBuf {
    let stem = base
        .file_stem()
        .map_or("shot".into(), |s| s.to_string_lossy().into_owned());
    let ext = base
        .extension()
        .map_or("png".into(), |s| s.to_string_lossy().into_owned());
    base.with_file_name(format!("{stem}-{at}.{ext}"))
}

fn take_screenshot(
    mut commands: Commands,
    time: Res<Time<Real>>,
    settings: Res<DevSettings>,
    asset_server: Res<AssetServer>,
    models: Query<&ModelScene>,
    grid: Res<Grid>,
    objects: Query<(), With<PlacedObject>>,
    ships: Query<&Ship>,
    peons: Query<(), With<Peon>>,
    players: Query<(), With<Player>>,
    wallet: Option<Res<Wallet>>,
    smooth: Res<view::SmoothTick>,
    offscreen: Res<Offscreen>,
    mut state: ResMut<DevState>,
) {
    let Some(base) = &settings.0.screenshot else {
        return;
    };
    if state.capturing {
        return;
    }
    let s = &settings.0;
    let planned = s.screenshot_at.len().max(1);
    if state.shots_saved >= planned {
        return;
    }
    let t = now(&time);
    let models_loaded = models
        .iter()
        .all(|model| asset_server.is_loaded_with_dependencies(&model.0));
    let settled = state.connected_at.is_some_and(|at| t - at > 2.0)
        && (!s.demo || state.demo_sent)
        && (s.select.is_none() || state.selected || state.shots_saved > 0)
        && t - state.last_change > 1.5
        && models_loaded;
    let (path, due) = match s.screenshot_at.get(state.shots_saved) {
        Some(&at) => (shot_path(base, at), t >= at),
        None => (base.clone(), true),
    };
    let deadline = s.exit_after.is_some_and(|limit| t > limit - 1.5);
    // Timed shots wait for their moment, and for models loading in.
    // A `--select` target can be fleeting (an inbound ship): take the shot
    // the moment it is held, without waiting for everything to settle.
    let target_held = s.select.is_some() && state.selected;
    let ready = due
        && (settled
            || ((s.screenshot_at.len() > 1 || target_held)
                && models_loaded
                && state.connected_at.is_some()));
    if !ready && !deadline {
        return;
    }
    if !settled {
        warn!("taking a screenshot before the scene settled");
    }
    let phases: Vec<String> = ships
        .iter()
        .map(|ship| {
            format!(
                "{} {} {}..{} at tick {:.1}",
                ship.callsign,
                ship.phase.label(),
                ship.phase_started,
                ship.phase_ends,
                smooth.tick
            )
        })
        .collect();
    info!(
        "world at {t:.1}s: {} chunks, {} floor tiles, {} walls, {} objects, ships {:?}, {} peons, {} players, wallet {}",
        grid.chunks().count(),
        grid.count(Layer::Floor),
        grid.count(Layer::WallNorth) + grid.count(Layer::WallWest),
        objects.iter().count(),
        phases,
        peons.iter().count(),
        players.iter().count(),
        wallet.map_or("unknown".into(), |w| w.balance.to_string()),
    );
    state.capturing = true;
    let shown = path.display().to_string();
    let shot = match &offscreen.0 {
        Some(image) => Screenshot::image(image.clone()),
        None => Screenshot::primary_window(),
    };
    commands
        .spawn(shot)
        .observe(save_to_disk(path))
        .observe(
            move |_: On<ScreenshotCaptured>, mut state: ResMut<DevState>| {
                info!("screenshot saved to {shown}");
                state.shots_saved += 1;
                state.capturing = false;
                // With a list of targets, move on to the next one.
                state.select_index += 1;
                state.selected = false;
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
    let planned = settings.0.screenshot_at.len().max(1);
    let waiting_for_shot = settings.0.screenshot.is_some() && state.shots_saved < planned;
    // Give a late screenshot a few seconds, but never hang.
    if !*sent && t >= limit && (!waiting_for_shot || t >= limit + 5.0) {
        info!("exiting after {t:.1}s");
        *sent = true;
        exit.write(AppExit::Success);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_parse() {
        assert_eq!(parse_speed("3"), Ok(GameSpeed::Fastest));
        assert!(parse_speed("4").is_err());
        assert_eq!(parse_focus("92.5, 80"), Ok(Vec2::new(92.5, 80.0)));
        assert!(parse_focus("1").is_err());
        assert_eq!(parse_times("20,35.5"), Ok(vec![20.0, 35.5]));
        assert_eq!(
            parse_ledger_period("yesterday"),
            Ok(ui::LedgerPeriodChoice::Yesterday)
        );
        assert!(parse_ledger_period("tomorrow").is_err());
        assert_eq!(
            shot_path(Path::new("/tmp/a/shot.png"), 20.0),
            PathBuf::from("/tmp/a/shot-20.png")
        );
    }

    #[test]
    fn demo_fits_the_starting_budget_with_its_grant() {
        let root = content::find_assets_root().expect("assets folder");
        let data = content::load_game_data(&root).expect("data");
        let cost = demo_cost(&data);
        // Building and staff from the starting money plus the dev grant,
        // leaving room for the first deliveries of fuel and goods.
        let budget = sim::economy::tuning::STARTING_BALANCE + mess::DEMO_GRANT
            - protocol::economy::Money::credits(4_000);
        assert!(cost <= budget, "the demo costs {cost}, budget {budget}");
        for command in demo_commands(&data) {
            if let BuildCommand::PlaceObject { def, .. } = command {
                assert!(data.object(&def).is_some(), "unknown object {def}");
            }
        }
    }
}
