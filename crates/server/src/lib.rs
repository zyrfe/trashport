//! The headless server app: [`sim::SimPlugins`] hosting on a UDP port.
//!
//! The dedicated server binary runs it on the main thread; the game runs it
//! on a background thread with [`ServerHandle::spawn`] and connects its own
//! client to it over UDP, like any other player.
//!
//! # Games in save slots
//!
//! [`GameOptions`] says how a game starts: unsaved, as a new game in a new
//! slot, or loaded from a slot. [`prepare_game`] checks and prepares that
//! before the app is built (it makes the slot, or reads and checks the save
//! and picks its map), and [`PreparedGame::apply`] puts it into the app;
//! [`ServerHandle::spawn_game`] does both for a server thread. A game in a
//! slot autosaves, saves at each new day, on a host's `SaveCommand`, and
//! when [`run`] stops it cleanly.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use bevy::app::PluginsState;
use bevy::log::LogPlugin;
use bevy::prelude::*;
use sim::SimPlugins;
use sim::grid::GridPlugin;
use sim::net::{ListenAddr, NetMode, NetPlugin};
use sim::protocol::save::SaveReason;
use sim::save::{
    ActiveSlot, LoadFailed, NewSlot, PendingLoad, SaveGame, SaveKind, SavesRoot, slots,
};
use sim::scenario::StartingScenario;

pub mod ports;

/// Server frame length. Replication is sent once a frame; simulation ticks
/// run on their own fixed clock inside frames.
pub const FRAME: Duration = Duration::from_micros(1_000_000 / 30);

#[derive(Clone, Debug)]
pub struct ServerOptions {
    /// UDP port. 0 picks a free one.
    pub port: u16,
    /// Map id from `maps.ron`; the first map when `None`.
    pub map: Option<String>,
    /// Install a logger. Leave off when another app in the process has one.
    pub log: bool,
    /// Stop after this long.
    pub exit_after: Option<Duration>,
    /// Whether and how the game is open to other players: see
    /// [`sim::net::HostOptions`]. Closed (solo) by default.
    pub hosting: sim::net::HostOptions,
}

impl Default for ServerOptions {
    fn default() -> Self {
        Self {
            port: sim::net::DEFAULT_PORT,
            map: None,
            log: true,
            exit_after: None,
            hosting: sim::net::HostOptions::default(),
        }
    }
}

/// Builds the headless server app.
pub fn server_app(options: &ServerOptions) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    if options.log {
        app.add_plugins(LogPlugin::default());
    }
    app.add_plugins(
        SimPlugins
            .set(NetPlugin {
                mode: NetMode::Host { port: options.port },
            })
            .set(GridPlugin {
                map: options.map.clone(),
            }),
    );
    app.insert_resource(options.hosting.clone());
    app
}

/// Runs a server app until it exits, `shutdown` is set, or `exit_after`
/// passes. Calls `ready` once after the first frame with the listening
/// address, or an error if the server could not start.
pub fn run(
    mut app: App,
    shutdown: &AtomicBool,
    exit_after: Option<Duration>,
    ready: impl FnOnce(Result<SocketAddr, String>),
) -> AppExit {
    while app.plugins_state() == PluginsState::Adding {
        std::thread::yield_now();
    }
    app.finish();
    app.cleanup();

    let started = Instant::now();
    let mut ready = Some(ready);
    loop {
        let frame_start = Instant::now();
        app.update();
        if let Some(ready) = ready.take() {
            let failed = app.world().get_resource::<LoadFailed>().cloned();
            match (failed, app.world().get_resource::<ListenAddr>()) {
                (Some(LoadFailed(reason)), _) => ready(Err(reason)),
                (None, Some(addr)) => ready(Ok(addr.0)),
                (None, None) => ready(Err("the server did not start; see the log".into())),
            }
        }
        if let Some(exit) = app.should_exit() {
            if exit.is_success() {
                save_on_exit(&mut app);
            }
            return exit;
        }
        let expired = exit_after.is_some_and(|limit| started.elapsed() >= limit);
        if shutdown.load(Ordering::Relaxed) || expired {
            info!("server stopping");
            save_on_exit(&mut app);
            if let Some(mut server) = app.world_mut().get_resource_mut::<sim::net::RenetServer>() {
                server.disconnect_all();
            }
            // One more frame to send the disconnects.
            app.update();
            return AppExit::Success;
        }
        std::thread::sleep(FRAME.saturating_sub(frame_start.elapsed()));
    }
}

/// Saves a game that has a slot as the server stops, waiting for any save
/// already being written.
fn save_on_exit(app: &mut App) {
    if app.world().contains_resource::<LoadFailed>() {
        return;
    }
    match sim::save::save_blocking(app.world_mut(), SaveReason::Shutdown) {
        Some(Ok(bytes)) => info!("saved on exit ({} KB)", bytes / 1024),
        Some(Err(err)) => error!("could not save on exit: {err}"),
        None => {}
    }
}

/// Mixes `seed` into every random source of the simulation: the same game
/// with different luck. 0 leaves the usual game.
pub fn seed_world(world: &mut World, seed: u64) {
    if seed == 0 {
        return;
    }
    world.insert_resource(sim::ships::ShipRng::with_seed(seed));
    world.insert_resource(sim::peons::PeonRng::with_seed(seed));
    world.insert_resource(sim::peons::staff::StaffRng::with_seed(seed));
    world.insert_resource(sim::wear::WearRng::with_seed(seed));
    world.insert_resource(sim::pests::PestRng::with_seed(seed));
    world.get_resource_or_init::<SaveGame>().seed = seed;
}

// ---------------------------------------------------------------------------
// Games in slots

/// How a game starts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum GameStart {
    /// Not saved: tests, demos, and anything else that does not want a slot.
    #[default]
    Unsaved,
    /// A new game in a new slot. Fails if the name is taken.
    New(NewGame),
    /// Carry on from a slot.
    Load(LoadGame),
}

/// A new game in a new slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewGame {
    /// The slot's name, as the player typed it.
    pub name: String,
    /// Scenario id; `None` for the inherited station.
    pub scenario: Option<String>,
    /// Whether the game has the guide.
    pub guide: bool,
    /// Map id; `None` for the first map.
    pub map: Option<String>,
    /// Mixed into every random source; 0 for the usual game.
    pub seed: u64,
}

impl NewGame {
    /// A normal new game named `name`: the inherited station with the guide.
    pub fn named(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            scenario: None,
            guide: true,
            map: None,
            seed: 0,
        }
    }
}

/// A slot to load.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadGame {
    /// The slot's name or id.
    pub slot: String,
    /// Which of its saves: the current one, or an older one to fall back on.
    pub save: SaveKind,
}

impl LoadGame {
    /// The latest save of a slot.
    pub fn latest(slot: impl Into<String>) -> Self {
        Self {
            slot: slot.into(),
            save: SaveKind::Current,
        }
    }
}

/// How a server's game starts and saves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameOptions {
    pub start: GameStart,
    /// The saves root; `None` for `TRASHPORT_SAVES` or the platform's data folder.
    pub saves: Option<PathBuf>,
    /// Real seconds between autosaves; 0 for none (it still saves at each
    /// new day and on exit).
    pub autosave_secs: u32,
}

impl Default for GameOptions {
    fn default() -> Self {
        Self {
            start: GameStart::Unsaved,
            saves: None,
            autosave_secs: sim::save::DEFAULT_AUTOSAVE_SECS,
        }
    }
}

impl GameOptions {
    pub fn new(start: GameStart) -> Self {
        Self {
            start,
            ..Default::default()
        }
    }

    pub fn root(&self) -> SavesRoot {
        SavesRoot::or_default(self.saves.clone())
    }
}

/// A game start checked and ready to go into a server app.
#[derive(Debug)]
pub struct PreparedGame {
    slot: Option<ActiveSlot>,
    load: Option<PendingLoad>,
    scenario: Option<StartingScenario>,
    seed: u64,
}

impl PreparedGame {
    /// The slot the game saves into, if any.
    pub fn slot(&self) -> Option<&ActiveSlot> {
        self.slot.as_ref()
    }

    /// Whether the game is loaded from a save.
    pub fn is_load(&self) -> bool {
        self.load.is_some()
    }

    /// Puts the game into a server app, before its first update. A game a
    /// person plays is built by its technicians: see
    /// [`sim::build::Construction`].
    pub fn apply(self, app: &mut App) {
        app.insert_resource(sim::build::Construction::Staffed);
        if let Some(slot) = self.slot {
            info!("saving into slot `{}` in {}", slot.id, slot.root);
            app.insert_resource(slot);
        }
        if let Some(load) = self.load {
            info!("loading {}", load.from);
            // A loaded game is never set up again: no scenario, no new guide.
            app.world_mut().remove_resource::<StartingScenario>();
            app.insert_resource(StartingScenario::default());
            app.insert_resource(load);
        } else if let Some(scenario) = self.scenario {
            app.insert_resource(scenario);
        }
        seed_world(app.world_mut(), self.seed);
    }
}

/// Checks a game start and gets it ready, before the server app is built:
/// makes the slot of a new game (refusing a name already taken), or reads
/// and checks the save of a loaded one and sets `options.map` to its map.
pub fn prepare_game(options: &mut ServerOptions, game: &GameOptions) -> Result<PreparedGame, String> {
    let root = game.root();
    match &game.start {
        GameStart::Unsaved => Ok(PreparedGame {
            slot: None,
            load: None,
            scenario: None,
            seed: 0,
        }),
        GameStart::New(new) => {
            let scenario = new
                .scenario
                .clone()
                .unwrap_or_else(|| sim::protocol::scenario::INHERITED_STATION.to_owned());
            let entry = slots::create_slot(
                &root,
                &NewSlot {
                    name: new.name.clone(),
                    scenario: Some(scenario.clone()),
                    map: new.map.clone(),
                    seed: new.seed,
                },
            )
            .map_err(|err| err.to_string())?;
            if new.map.is_some() {
                options.map = new.map.clone();
            }
            Ok(PreparedGame {
                slot: Some(ActiveSlot {
                    root,
                    id: entry.id,
                    name: entry.meta.name,
                    autosave_secs: game.autosave_secs,
                    save_at_start: true,
                }),
                load: None,
                scenario: Some(StartingScenario::new_game(scenario).with_guide(new.guide)),
                seed: new.seed,
            })
        }
        GameStart::Load(load) => {
            let entry = slots::find_slot_named(&root, &load.slot).map_err(|err| err.to_string())?;
            let path = entry.dir.join(load.save.file_name());
            if !path.is_file() {
                return Err(format!(
                    "slot “{}” has no {}",
                    entry.meta.name,
                    load.save.label().to_lowercase()
                ));
            }
            let pending = PendingLoad::read(&path).map_err(|err| {
                format!("cannot load slot “{}” ({}): {err}", entry.meta.name, load.save)
            })?;
            let map = pending.file.header.info.map.clone();
            if !map.is_empty() {
                options.map = Some(map);
            }
            Ok(PreparedGame {
                slot: Some(ActiveSlot {
                    root,
                    id: entry.id,
                    name: entry.meta.name,
                    autosave_secs: game.autosave_secs,
                    save_at_start: false,
                }),
                load: Some(pending),
                scenario: None,
                seed: 0,
            })
        }
    }
}

/// A server running on a background thread.
pub struct ServerHandle {
    /// Where the server listens. The port is the real one when 0 was asked for.
    pub addr: SocketAddr,
    shutdown: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl ServerHandle {
    /// Starts a server thread and waits until it listens.
    pub fn spawn(options: ServerOptions) -> Result<Self, String> {
        Self::spawn_with(options, |_| {})
    }

    /// As [`ServerHandle::spawn`], calling `configure` on the server app
    /// before it runs: to choose how the game starts, for example
    /// `app.insert_resource(sim::scenario::StartingScenario::inherited_station())`.
    pub fn spawn_with(
        options: ServerOptions,
        configure: impl FnOnce(&mut App) + Send + 'static,
    ) -> Result<Self, String> {
        let shutdown = Arc::new(AtomicBool::new(false));
        let (ready_tx, ready_rx) = mpsc::channel();
        let flag = shutdown.clone();
        let thread = std::thread::Builder::new()
            .name("server".into())
            .spawn(move || {
                let mut app = server_app(&options);
                configure(&mut app);
                run(app, &flag, options.exit_after, |result| {
                    let _ = ready_tx.send(result);
                });
            })
            .map_err(|err| format!("cannot start the server thread: {err}"))?;
        let addr = ready_rx
            .recv_timeout(Duration::from_secs(30))
            .map_err(|_| "the server did not start in time".to_owned())??;
        Ok(Self {
            addr,
            shutdown,
            thread: Some(thread),
        })
    }

    /// Starts a server thread for `game` and waits until it listens:
    /// errors in the slot or the save come back here, before or as the
    /// server starts. `configure` runs on the app after the game is put in.
    pub fn spawn_game(
        mut options: ServerOptions,
        game: GameOptions,
        configure: impl FnOnce(&mut App) + Send + 'static,
    ) -> Result<Self, String> {
        let prepared = prepare_game(&mut options, &game)?;
        Self::spawn_with(options, move |app| {
            prepared.apply(app);
            configure(app);
        })
    }

    /// Stops the server and waits for its thread.
    pub fn shutdown(mut self) {
        self.stop();
    }

    fn stop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for ServerHandle {
    fn drop(&mut self) {
        self.stop();
    }
}
