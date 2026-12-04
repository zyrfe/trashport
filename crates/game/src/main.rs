//! The shipped game: the client plus an in-process server.
//!
//! - `game` hosts on `--port` (default 7777) and connects to itself over UDP,
//!   the same way a remote player connects. Nobody else can join: the router
//!   is never asked for anything.
//! - `game --host` opens the game to friends: it asks the router to open the
//!   port and logs a join code (`--no-portmap` skips the router;
//!   `--public-address <ip>` names an address you forwarded by hand).
//! - `game --join <code>` joins a host with the join code it logged.
//! - A hosted new game starts with the inherited gas station and the guide
//!   (`--scenario <id>` picks another starting scenario from
//!   `scenarios.ron`; `--scenario empty` is the bare lot, still with the
//!   guide). The dev demos build their own port on an empty lot, with no
//!   guide. A joining client takes whatever the host has.
//!
//! Dev flags: `--demo`, `--demo-puppets`, `--demo-mess`, `--screenshot
//! <path.png>`, `--screenshot-at <t1,t2>`, `--exit-after <seconds>`,
//! `--level <n>`, `--speed <0-3>`, `--focus <x,z>`, `--zoom <metres>`,
//! `--pitch <degrees>`, `--yaw <radians>`, `--select <what>`, `--follow`,
//! `--ledger`, `--ledger-period <today|yesterday|all>`, `--low-walls`,
//! `--staff`, `--overlay`, `--tool <name>`, `--object <id>`, `--cursor
//! <x,z>`, `--demo-promenade`, `--research`, `--port-panel`, `--rooms`,
//! `--room-type <id>`, `--drag <x,z>`, `--bay <side>`, `--window <WxH>`,
//! `--offscreen`, `--guide-step <id>`, `--intro`, `--no-intro`,
//! `--guide-collapsed`, `--guide-fix <what>`, `--guide-standin`. See the
//! `devtools` crate.

mod session;

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;

use bevy::asset::AssetMetaCheck;
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, WindowResolution};
use bevy::winit::WinitSettings;
use clap::Parser;
use client::ClientPlugins;
use devtools::{DevServer, DevServerModes, DevToolsPlugin};
use server::{GameOptions, GameStart, LoadGame, NewGame, ServerHandle, ServerOptions};
use session::{Hosted, MenuScript, PauseAtStart, Session};
use sim::SimPlugins;
use sim::content::{ContentPlugin, find_assets_root};
use sim::net::{DEFAULT_PORT, HostOptions, JoinCode, NetMode, NetPlugin};
use sim::protocol::clock::GameSpeed;
use sim::scenario::StartingScenario;

/// Trashport.
#[derive(Parser, Debug)]
struct Args {
    /// Join a running game with the host's join code (`TP1-...`) instead
    /// of hosting.
    #[arg(long, value_name = "CODE")]
    join: Option<String>,
    /// Host for friends: ask the router to open the port and log a join code.
    #[arg(long, conflicts_with = "join")]
    host: bool,
    /// With `--host`: do not ask the router to open the port.
    #[arg(long, requires = "host")]
    no_portmap: bool,
    /// With `--host`: the address friends reach you at, `IP` or `IP:PORT`,
    /// for a port you forwarded by hand.
    #[arg(long, value_name = "IP[:PORT]", requires = "host", value_parser = sim::net::parse_public_address)]
    public_address: Option<SocketAddr>,
    /// UDP port to host on.
    #[arg(long, default_value_t = DEFAULT_PORT)]
    port: u16,
    /// Map id from assets/data/maps.ron, when hosting.
    #[arg(long)]
    map: Option<String>,
    /// Build a small demo port after connecting.
    #[arg(long)]
    demo: bool,
    /// Save a screenshot once the scene has settled.
    #[arg(long, value_name = "PATH")]
    screenshot: Option<PathBuf>,
    /// Quit after this many seconds.
    #[arg(long, value_name = "SECONDS")]
    exit_after: Option<f32>,
    /// Level to show first.
    #[arg(long)]
    level: Option<u8>,
    /// Take screenshots at these times (seconds, comma separated) instead
    /// of once when settled. Saved as `<stem>-<t>.png`.
    #[arg(long, value_name = "T1,T2")]
    screenshot_at: Option<String>,
    /// Host only: a fake ship and walkers on the server, for testing drawing.
    #[arg(long)]
    demo_puppets: bool,
    /// Host only: this many puppet passengers walking loops round the site's
    /// focus, for measuring drawing cost (`--fps` logs it).
    #[arg(long, value_name = "N")]
    demo_crowd: Option<u32>,
    /// Host only: fast-forward the mess (grime, litter, a full bin, a broken
    /// cabinet, a found nest) once the demo stands, for screenshots.
    #[arg(long)]
    demo_mess: bool,
    /// Build at once instead of by technicians, for testing.
    #[arg(long)]
    instant_build: bool,
    /// Ask for a game speed once connected: 0 (pause), 1, 2 or 3.
    #[arg(long, value_parser = devtools::parse_speed)]
    speed: Option<GameSpeed>,
    /// Aim the camera at this tile, `x,z`.
    #[arg(long, value_name = "X,Z", value_parser = devtools::parse_focus)]
    focus: Option<Vec2>,
    /// Camera distance in metres.
    #[arg(long, value_name = "METRES")]
    zoom: Option<f32>,
    /// Open the inspector on the first cabinet, drink, food, tank, pump, pad,
    /// ship or peon (or object id) to exist; or on a room (`room`,
    /// `room:<type>`, `room:broken`), or a clerk, cook, passenger, or a peon
    /// eating, sitting, using the toilet, serving or queuing.
    #[arg(long, value_name = "WHAT")]
    select: Option<String>,
    /// Open the ledger.
    #[arg(long)]
    ledger: bool,
    /// Open the staff panel.
    #[arg(long)]
    staff: bool,
    /// Turn the cleanliness overlay on.
    #[arg(long)]
    overlay: bool,
    /// Camera pitch in degrees above the horizon.
    #[arg(long, value_name = "DEGREES")]
    pitch: Option<f32>,
    /// Camera yaw in radians.
    #[arg(long, value_name = "RADIANS")]
    yaw: Option<f32>,
    /// Keep the camera on the `--select` target.
    #[arg(long)]
    follow: bool,
    /// The ledger period to show: today, yesterday or all.
    #[arg(long, value_parser = devtools::parse_ledger_period)]
    ledger_period: Option<client::ui::LedgerPeriodChoice>,
    /// Start with low walls.
    #[arg(long)]
    low_walls: bool,
    /// Start with a build tool: select, floor, wall, objects, rooms or
    /// bulldoze.
    #[arg(long, value_parser = devtools::parse_tool)]
    tool: Option<client::buildtools::Tool>,
    /// The object the object tool places.
    #[arg(long, value_name = "ID")]
    object: Option<String>,
    /// Pin the cursor to this tile, `x,z`, to capture the placement ghost.
    #[arg(long, value_name = "X,Z", value_parser = devtools::parse_focus)]
    cursor: Option<Vec2>,
    /// Render into an image and screenshot that, with the window hidden and
    /// unfocused, for captures that do not steal focus and work while the
    /// screen is locked.
    #[arg(long)]
    offscreen: bool,
    /// Host only: build a small promenade of furnished, staffed bays along a
    /// concourse between two pads, with passenger ships allowed early.
    #[arg(long)]
    demo_promenade: bool,
    /// Open the research panel.
    #[arg(long)]
    research: bool,
    /// Open the port panel (`--port` is the UDP port).
    #[arg(long)]
    port_panel: bool,
    /// Open the rooms list.
    #[arg(long)]
    rooms: bool,
    /// The room type the room tool designates, by id in rooms.ron.
    #[arg(long, value_name = "ID")]
    room_type: Option<String>,
    /// With `--tool rooms` and `--cursor`, hold a drag from the cursor tile
    /// to this tile, `x,z`, to capture the designation preview.
    #[arg(long, value_name = "X,Z", value_parser = devtools::parse_focus)]
    drag: Option<Vec2>,
    /// Turn the room tool's bay option on, with this side open (north,
    /// east, south or west).
    #[arg(long, value_parser = devtools::parse_side)]
    bay: Option<sim::protocol::rooms::Side>,
    /// Log the frame time every two seconds.
    #[arg(long)]
    fps: bool,
    /// Dev stand-in: at this many seconds, show the next class's moment on
    /// this client only, as if the server had announced it.
    #[arg(long, value_name = "SECONDS")]
    celebrate: Option<f32>,
    /// Send one room designation once connected: `kind@x0,z0,x1,z1`.
    #[arg(long, value_name = "KIND@X0,Z0,X1,Z1", value_parser = devtools::parse_designate)]
    designate: Option<(String, sim::protocol::coords::TileRect)>,
    /// Scroll the open research, port or rooms panel down this many pixels.
    #[arg(long, value_name = "PIXELS")]
    scroll: Option<f32>,
    /// Render on the main thread instead of a pipelined render thread.
    #[arg(long)]
    no_pipelined: bool,
    /// Window size in logical pixels, `WIDTHxHEIGHT`, instead of maximized.
    #[arg(long, value_name = "WxH", value_parser = parse_window)]
    window: Option<(u32, u32)>,
    /// The starting scenario of a new game, when hosting: `inherited_station`
    /// (the default) or `empty`. The demos always start on an empty lot.
    #[arg(long, value_name = "ID")]
    scenario: Option<String>,
    /// Put this step of the guide in focus, to capture its pointer.
    #[arg(long, value_name = "ID")]
    guide_step: Option<String>,
    /// Hold the scenario's introduction card open.
    #[arg(long)]
    intro: bool,
    /// Dev stand-in: a made-up guide and introduction on this client only.
    #[arg(long)]
    guide_standin: bool,
    /// Leave the scenario's introduction out, for captures.
    #[arg(long)]
    no_intro: bool,
    /// Start with the guide folded to one line.
    #[arg(long)]
    guide_collapsed: bool,
    /// Send fixes for the starting problems through the real commands a few
    /// seconds in: `tank`, `drinks`, `janitor`, `technician`, comma separated.
    #[arg(long, value_name = "WHAT,..", value_delimiter = ',')]
    guide_fix: Vec<String>,
    /// Skip this guide step through the real command a few seconds in.
    #[arg(long, value_name = "ID")]
    guide_skip: Option<String>,
    /// Play in this save slot, by name or id: load its latest save, or with
    /// `--new` start a new game in it (with `--scenario`, if given).
    #[arg(long, value_name = "NAME")]
    slot: Option<String>,
    /// With `--slot`: make the slot and start a new game in it.
    #[arg(long, requires = "slot")]
    new: bool,
    /// Load the most recently played slot.
    #[arg(long = "continue", conflicts_with = "slot")]
    continue_game: bool,
    /// The saves folder, instead of `TRASHPORT_SAVES` or the platform's.
    #[arg(long, value_name = "DIR")]
    saves: Option<PathBuf>,
    /// Open on this menu screen: main, new, load, join, or pause (the
    /// in-game menu, once a game started by another flag is up).
    #[arg(long, value_name = "SCREEN", value_parser = session::parse_screen)]
    menu: Option<client::ui::menu::Screen>,
    /// Menu actions at set times, `seconds:action,...`: save, pause,
    /// tomenu, quit, continue, new:<name>, load:<slot>, join:<code>,
    /// code:<text>, open.
    #[arg(long, value_name = "SCRIPT", value_parser = session::parse_script)]
    menu_script: Option<MenuScript>,
}

fn parse_window(value: &str) -> Result<(u32, u32), String> {
    let (w, h) = value
        .split_once('x')
        .ok_or_else(|| format!("window must be `WIDTHxHEIGHT`, not `{value}`"))?;
    match (w.trim().parse(), h.trim().parse()) {
        (Ok(w), Ok(h)) if w >= 320 && h >= 240 => Ok((w, h)),
        _ => Err(format!("window must be `WIDTHxHEIGHT`, not `{value}`")),
    }
}

fn main() -> AppExit {
    let args = Args::parse_from(without_cocoa_defaults(std::env::args_os()));
    stay_out_of_app_nap();
    let screenshot_at = match args.screenshot_at.as_deref().map(devtools::parse_times) {
        Some(Ok(times)) => times,
        Some(Err(err)) => {
            eprintln!("{err}");
            return AppExit::error();
        }
        None => Vec::new(),
    };
    let Some(assets) = find_assets_root() else {
        eprintln!("cannot find the assets folder; set TRASHPORT_ASSETS");
        return AppExit::error();
    };

    // The client app goes first so its logger is the process logger.
    let mut app = App::new();
    let mut defaults = DefaultPlugins.build();
    if args.no_pipelined {
        defaults = defaults.disable::<bevy::render::pipelined_rendering::PipelinedRenderingPlugin>();
    }
    app.add_plugins(
        defaults
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Trashport".into(),
                    resolution: match args.window {
                        Some((w, h)) => WindowResolution::new(w, h),
                        None => WindowResolution::new(1600, 900),
                    },
                    // `--offscreen` renders into an image, so its window is
                    // never shown and never takes focus: dev captures and
                    // test runs do not jump in front of whatever you are
                    // doing. Unfocused also keeps macOS from activating the
                    // app at launch.
                    visible: !args.offscreen,
                    focused: !args.offscreen,
                    ..default()
                }),
                ..default()
            })
            .set(AssetPlugin {
                file_path: assets.to_string_lossy().into_owned(),
                meta_check: AssetMetaCheck::Never,
                ..default()
            }),
    );

    // An unknown scenario would stop the server thread; say so here instead.
    if let Some(id) = &args.scenario
        && args.join.is_none()
    {
        match sim::content::load_game_data(&assets) {
            Ok(data) if data.scenario(id).is_none() => {
                let known: Vec<&str> = data.scenarios.scenarios.iter().map(|s| s.id.as_str()).collect();
                eprintln!("no scenario `{id}`; scenarios.ron has {}", known.join(", "));
                return AppExit::error();
            }
            Err(err) => {
                eprintln!("{err}");
                return AppExit::error();
            }
            Ok(_) => {}
        }
    }
    let saves = sim::save::SavesRoot::or_default(args.saves.clone());
    // A plain run opens on the main menu; flags that start a game go
    // straight in, and use no save slot unless one is named.
    let slot_game = args.slot.is_some() || args.continue_game;
    let straight_in = args.join.is_some()
        || args.scenario.is_some()
        || slot_game
        || args.demo
        || args.demo_puppets
        || args.demo_mess
        || args.demo_promenade
        || args.demo_crowd.is_some()
        || args.guide_step.is_some()
        || !args.guide_fix.is_empty()
        || args.guide_skip.is_some()
        || args.guide_standin
        || args.intro
        || args.select.is_some()
        || args.designate.is_some()
        || args.celebrate.is_some()
        || args.tool.is_some()
        || args.host
        || matches!(args.menu, Some(client::ui::menu::Screen::Pause));
    let menu_run = !straight_in;
    // The dev demos build their own port on an empty lot, guide skipped.
    let demo_lot = args.join.is_none()
        && (args.demo
            || args.demo_puppets
            || args.demo_mess
            || args.demo_promenade
            || args.demo_crowd.is_some());
    let (mode, server) = match &args.join {
        _ if menu_run => (NetMode::TestClient, None),
        Some(code) => match JoinCode::parse(code) {
            Ok(code) => (NetMode::Connect(code), None),
            Err(err) => {
                eprintln!("{}", err.message());
                return AppExit::error();
            }
        },
        None => {
            let options = ServerOptions {
                port: args.port,
                map: args.map.clone(),
                log: false,
                exit_after: None,
                hosting: HostOptions {
                    open: args.host,
                    portmap: !args.no_portmap,
                    public_address: args.public_address,
                    ..Default::default()
                },
            };
            let modes = DevServerModes {
                puppets: args.demo_puppets,
                demo: args.demo || args.demo_puppets || args.demo_mess,
                mess: args.demo_mess,
                promenade: args.demo_promenade,
                crowd: args.demo_crowd.unwrap_or(0),
                instant_build: args.instant_build,
            };
            // A new game starts with the inherited station and the guide;
            // the demos build their own port on an empty lot, guideless.
            let scenario = if demo_lot {
                StartingScenario::default()
            } else {
                StartingScenario::new_game(
                    args.scenario
                        .clone()
                        .unwrap_or_else(|| sim::protocol::scenario::INHERITED_STATION.to_owned()),
                )
            };
            let spawned = if slot_game {
                // A game in a save slot: loaded, or new with `--new`.
                let start = match (&args.slot, args.new) {
                    (Some(name), true) => {
                        let mut new = NewGame::named(name.clone());
                        new.scenario = args.scenario.clone();
                        new.map = args.map.clone();
                        GameStart::New(new)
                    }
                    (Some(name), false) => GameStart::Load(LoadGame::latest(name.clone())),
                    (None, _) => {
                        let list = sim::save::slots::list_slots(&saves);
                        match client::ui::menu::continue_slot(&list) {
                            Some(slot) => GameStart::Load(LoadGame::latest(slot.id.0.clone())),
                            None => {
                                eprintln!("no saved game to continue in {saves}");
                                return AppExit::error();
                            }
                        }
                    }
                };
                let game = GameOptions {
                    start,
                    saves: args.saves.clone(),
                    ..Default::default()
                };
                let instant = args.instant_build;
                ServerHandle::spawn_game(options, game, move |app| {
                    if instant {
                        app.insert_resource(sim::build::Construction::Instant);
                    }
                })
                .map(Hosted::Plain)
            } else {
                DevServer::spawn_scenario(options, modes, scenario).map(Hosted::Dev)
            };
            match spawned {
                Ok(server) => {
                    let addr = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), server.port());
                    (NetMode::Join { addr }, Some(server))
                }
                Err(err) => {
                    error!("{err}");
                    return AppExit::error();
                }
            }
        }
    };

    app.add_plugins((
        SimPlugins
            .set(ContentPlugin { root: Some(assets) })
            .set(NetPlugin { mode }),
        ClientPlugins,
        DevToolsPlugin {
            screenshot: args.screenshot,
            screenshot_at,
            exit_after: args.exit_after,
            demo: (args.demo || args.demo_puppets || args.demo_mess || args.demo_promenade)
                && server.is_some(),
            level: args.level,
            speed: args.speed,
            focus: args.focus,
            zoom: args.zoom,
            select: args.select,
            ledger: args.ledger,
            staff: args.staff,
            overlay: args.overlay,
            pitch: args.pitch,
            yaw: args.yaw,
            follow: args.follow,
            ledger_period: args.ledger_period,
            low_walls: args.low_walls,
            tool: args.tool,
            object: args.object,
            cursor: args.cursor,
            offscreen: args.offscreen,
            promenade: args.demo_promenade && server.is_some(),
            research: args.research,
            port: args.port_panel,
            rooms: args.rooms,
            room_type: args.room_type,
            drag: args.drag,
            bay: args.bay,
            fps: args.fps,
            celebrate: args.celebrate,
            designate: args.designate,
            scroll: args.scroll,
            guide_step: args.guide_step,
            intro: args.intro,
            guide_standin: args.guide_standin,
            skip_guide: demo_lot,
            no_intro: args.no_intro,
            guide_collapsed: args.guide_collapsed,
            guide_fix: args.guide_fix,
            guide_skip: args.guide_skip,
        },
    ))
    // Keep updating in the background: this client is in a live multiplayer game.
    .insert_resource(WinitSettings::continuous());
    app.insert_resource(Session {
        server,
        port: args.port,
        saves: args.saves.clone(),
        portmap: !args.no_portmap,
        public_address: args.public_address,
        relaunch_args: session::relaunch_args(&std::env::args_os().collect::<Vec<_>>()),
    })
    .insert_resource(client::ui::menu::MenuContext {
        saves: saves.clone(),
        enabled: menu_run,
    })
    .insert_resource(args.menu_script.clone().unwrap_or_default())
    .add_systems(Update, (session::handle_requests, session::run_script, session::open_pause_when_connected));
    if menu_run {
        let screen = args.menu.unwrap_or(client::ui::menu::Screen::Main);
        let mut state = client::ui::menu::MenuState::default();
        state.go(screen, &saves);
        app.insert_resource(state);
        info!("opening on the {screen:?} menu; saves in {saves}");
    } else if args.menu == Some(client::ui::menu::Screen::Pause) {
        app.insert_resource(PauseAtStart);
    }
    if args.window.is_none() && !args.offscreen {
        app.add_systems(Startup, maximize);
    }

    let exit = app.run();
    // Stop the server this client hosts, saving its game.
    if let Some(mut session) = app.world_mut().remove_resource::<Session>()
        && let Some(server) = session.server.take()
    {
        server.shutdown();
    }
    exit
}

/// Starts maximized, never fullscreen.
fn maximize(mut window: Single<&mut Window, With<PrimaryWindow>>) {
    window.set_maximized(true);
}

/// Tells macOS the game is busy for as long as it runs, so App Nap does not
/// slow it to a crawl while its window is hidden or covered. The game is
/// also the server: a host who tabs away is still running the port for
/// everyone in it, and an `--offscreen` capture has no visible window at
/// all. The machine may still go to sleep when left idle.
#[cfg(target_os = "macos")]
fn stay_out_of_app_nap() {
    use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};
    let activity = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
        NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
        &NSString::from_str("Running the port"),
    );
    // Held until the process ends.
    std::mem::forget(activity);
}

#[cfg(not(target_os = "macos"))]
fn stay_out_of_app_nap() {}

/// The command line without Cocoa's own `-NSKey value` pairs, which AppKit
/// reads as user defaults, so the argument parser does not refuse them.
fn without_cocoa_defaults(
    args: impl IntoIterator<Item = std::ffi::OsString>,
) -> Vec<std::ffi::OsString> {
    let mut out = Vec::new();
    let mut skip_value = false;
    for arg in args {
        if skip_value {
            skip_value = false;
            continue;
        }
        if arg.to_str().is_some_and(|a| a.starts_with("-NS")) {
            skip_value = true;
            continue;
        }
        out.push(arg);
    }
    out
}
