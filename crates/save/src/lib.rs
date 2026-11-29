//! Saving and loading: slots on disk, the versioned file format, the section
//! registry each area crate adds its state to, and the entity id map.
//!
//! Headless. The plugin is in `sim::SimPlugins` straight after the clock, so
//! the area crates after it can register their sections. Shared types are
//! in `protocol::save`; the design note is in `crates/grid/src/save.rs`.
//!
//! - **Slots** ([`slots`]): folders under the saves root, with a metadata
//!   file and rotated older saves. Usable with no game running.
//! - **The file** ([`format`]): a header (versions, the data it was made
//!   against, a summary) and named, versioned, length-prefixed sections.
//! - **Sections** ([`section`]): each area crate implements [`Section`] for
//!   its state and adds it with [`SaveAppExt::add_save_section`]. Only
//!   authoritative state is saved; everything derived is rebuilt by the
//!   ordinary systems in the first frame after a load.
//! - **When**: on a [`SaveCommand`] from the host, every
//!   [`SaveStatus::autosave_secs`] of real time, at each new game day, and
//!   when the server stops ([`save_blocking`]). The state is captured on the
//!   tick, in `Last`, and encoded and written on another thread.
//! - **Loading**: insert [`PendingLoad`] before the app's first update. The
//!   save is restored in `PostStartup`, in [`LoadSystems`], after every
//!   area's `Startup` and before the scenario would be applied.
//!
//! [`SaveCommand`]: protocol::save::SaveCommand
//! [`SaveStatus::autosave_secs`]: protocol::save::SaveStatus::autosave_secs

pub mod content;
pub mod format;
pub mod section;
pub mod slots;

use std::sync::mpsc;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use net::is_server;
use protocol::build::PlacedObject;
use protocol::clock::GameClock;
use protocol::defs::{GameData, ObjectKind};
use protocol::economy::{Money, Wallet};
use protocol::feedback::CommandRejected;
use protocol::players::{Player, PlayerId};
use protocol::profile::PortProfile;
use protocol::rooms::Room;
use protocol::save::{SaveCommand, SaveFinished, SaveReason, SaveStatus};
use protocol::scenario::ScenarioInfo;
use protocol::site::Site;
use serde::{Deserialize, Serialize};

pub use content::SavedContent;
pub use format::{SaveError, SaveFile, SaveInfo};
pub use section::{
    RestoreReport, SaveAppExt, SaveEntities, SaveRegistry, Section, Snapshot, capture, restore,
    saved_content,
};
pub use slots::{NewSlot, SaveKind, SavesRoot, SlotEntry, SlotId, SlotMeta, SlotState};

/// Autosave every five minutes of real time unless told otherwise.
pub const DEFAULT_AUTOSAVE_SECS: u32 = 300;

pub struct SavePlugin;

/// Where a pending load is restored, in `PostStartup`. A scenario's set-up
/// runs after it, and finds the loaded world already set up.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LoadSystems;

impl Plugin for SavePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SaveRegistry>()
            .init_resource::<SaveGame>()
            .init_resource::<SaveWorker>()
            .replicate_resource::<SaveStatus>()
            .add_client_message::<SaveCommand>(Channel::Ordered)
            .add_server_message::<SaveFinished>(Channel::Ordered)
            .add_save_section::<GameSection>()
            .add_save_section::<ClockSection>()
            .add_systems(Startup, spawn_status.run_if(is_server))
            .add_systems(
                PostStartup,
                load_pending.in_set(LoadSystems).run_if(is_server),
            )
            .add_systems(
                Update,
                (receive_save_commands, count_play_time)
                    .after(clock::CommandStep::Research)
                    .run_if(is_server),
            )
            .add_systems(
                Last,
                (finish_saves, request_timed_saves, start_saves)
                    .chain()
                    .run_if(is_server),
            );
    }
}

// ---------------------------------------------------------------------------
// The game's own section: seed and play time

/// What the save crate keeps about the game itself.
#[derive(Resource, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SaveGame {
    /// The seed every random source was mixed with when the game began; 0
    /// for the usual game. Recorded for the slot's metadata; the random
    /// sources' own state is saved by their crates.
    pub seed: u64,
    /// Real seconds the game has run, over every session.
    pub played_secs: f64,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
#[derive(Default)]
struct GameSection {
    game: SaveGame,
}

impl Section for GameSection {
    const NAME: &'static str = "game";

    fn capture(world: &mut World, _: &mut SaveEntities) -> Self {
        Self {
            game: world
                .get_resource::<SaveGame>()
                .cloned()
                .unwrap_or_default(),
        }
    }

    fn restore(self, world: &mut World) -> Result<(), String> {
        world.insert_resource(self.game);
        Ok(())
    }
}

/// The clock: every deadline elsewhere is an absolute tick, so the tick
/// comes back first and as it was.
#[derive(Serialize, Deserialize)]
struct ClockSection {
    clock: GameClock,
}

impl Section for ClockSection {
    const NAME: &'static str = "clock";

    fn capture(world: &mut World, _: &mut SaveEntities) -> Self {
        Self {
            clock: world
                .get_resource::<GameClock>()
                .cloned()
                .unwrap_or_default(),
        }
    }

    fn restore(self, world: &mut World) -> Result<(), String> {
        match world.get_resource_mut::<GameClock>() {
            Some(mut clock) => *clock = self.clock,
            None => return Err("the world has no clock".into()),
        }
        Ok(())
    }
}

fn count_play_time(time: Res<Time<Real>>, mut game: ResMut<SaveGame>) {
    game.played_secs += time.delta_secs_f64();
}

// ---------------------------------------------------------------------------
// Summaries

/// The header's summary of the world as it is now.
pub fn save_info(world: &mut World, reason: Option<SaveReason>) -> SaveInfo {
    let clock = world
        .get_resource::<GameClock>()
        .cloned()
        .unwrap_or_default();
    let game = world
        .get_resource::<SaveGame>()
        .cloned()
        .unwrap_or_default();
    let map = world
        .get_resource::<Site>()
        .map(|site| site.map.clone())
        .unwrap_or_default();
    let (scenario, scenario_name) = world
        .get_resource::<ScenarioInfo>()
        .map(|info| (Some(info.id.clone()), Some(info.name.clone())))
        .unwrap_or_default();
    let class_rank = world
        .get_resource::<PortProfile>()
        .map_or(0, |profile| profile.class.0);
    let data = world.get_resource::<GameData>();
    let port_class = data
        .and_then(|data| data.profile.classes.get(class_rank as usize))
        .map(|class| class.name.clone())
        .unwrap_or_else(|| format!("Class {}", class_rank + 1));
    let pad_defs: Vec<String> = data
        .map(|data| {
            data.objects
                .iter()
                .filter(|def| def.kind == ObjectKind::LandingPad)
                .map(|def| def.id.clone())
                .collect()
        })
        .unwrap_or_default();
    let pads = world
        .query::<&PlacedObject>()
        .iter(world)
        .filter(|object| pad_defs.contains(&object.def))
        .count() as u32;
    let rooms = world.query::<&Room>().iter(world).count() as u32;
    let wallet = world
        .get_resource::<Wallet>()
        .map_or(Money::ZERO, |wallet| wallet.balance);
    let slot = world
        .get_resource::<ActiveSlot>()
        .map(|slot| slot.name.clone())
        .unwrap_or_default();
    let day = clock.day();
    let plural = |n: u32, one: &str| {
        if n == 1 {
            format!("1 {one}")
        } else {
            format!("{n} {one}s")
        }
    };
    let summary = format!(
        "{port_class} · Day {day} · {} · {}",
        plural(pads, "pad"),
        plural(rooms, "room")
    );
    SaveInfo {
        slot,
        scenario,
        scenario_name,
        map,
        seed: game.seed,
        tick: clock.tick,
        day,
        time: format!("{:02}:{:02}", clock.hour(), clock.minute()),
        port_class,
        class_rank,
        wallet: wallet.0,
        played_secs: game.played_secs as u64,
        saved_at: slots::now_secs(),
        reason: reason.map(|r| format!("{r:?}")).unwrap_or_default(),
        pads,
        rooms,
        summary,
    }
}

/// Captures and encodes the world as a whole save file, on this thread.
pub fn save_bytes(world: &mut World) -> Result<Vec<u8>, SaveError> {
    let info = save_info(world, None);
    capture(world, info).encode()
}

// ---------------------------------------------------------------------------
// The slot the game saves into, and loading

/// The slot this game saves into. Without it the game is not saved.
#[derive(Resource, Clone, Debug)]
pub struct ActiveSlot {
    pub root: SavesRoot,
    pub id: SlotId,
    /// The slot's name, as the player chose it.
    pub name: String,
    /// Real seconds between autosaves; 0 for none.
    pub autosave_secs: u32,
    /// Save once the first frame is done: a new game, so the slot can be
    /// loaded at once.
    pub save_at_start: bool,
}

/// A save to restore into this app before its first tick. Insert before the
/// first `app.update()`.
#[derive(Resource, Clone, Debug)]
pub struct PendingLoad {
    pub file: SaveFile,
    /// Where it was read from, for messages.
    pub from: String,
}

impl PendingLoad {
    pub fn new(file: SaveFile, from: impl Into<String>) -> Self {
        Self {
            file,
            from: from.into(),
        }
    }

    /// Reads and checks a save file.
    pub fn read(path: &std::path::Path) -> Result<Self, SaveError> {
        Ok(Self::new(
            slots::read_save(path)?,
            path.display().to_string(),
        ))
    }
}

/// Inserted when a pending load failed: the app exits with an error, and a
/// server reports the reason.
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct LoadFailed(pub String);

/// Inserted when a pending load succeeded.
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct Loaded {
    pub from: String,
    pub info: SaveInfo,
    pub report: RestoreReport,
}

fn load_pending(world: &mut World) {
    let Some(pending) = world.remove_resource::<PendingLoad>() else {
        return;
    };
    let started = Instant::now();
    match restore(world, &pending.file) {
        Ok(report) => {
            info!(
                "loaded {} ({}) in {:.0} ms",
                pending.from,
                pending.file.header.info.summary,
                started.elapsed().as_secs_f64() * 1000.0
            );
            let day = world.get_resource::<GameClock>().map(|c| c.day());
            let mut worker = world.resource_mut::<SaveWorker>();
            worker.last_day = day;
            world.insert_resource(Loaded {
                from: pending.from,
                info: pending.file.header.info.clone(),
                report,
            });
        }
        Err(err) => {
            let reason = format!("cannot load {}: {err}", pending.from);
            error!("{reason}");
            world.insert_resource(LoadFailed(reason));
            world.write_message(AppExit::error());
        }
    }
}

// ---------------------------------------------------------------------------
// Saving while the game runs

fn spawn_status(mut commands: Commands, slot: Option<Res<ActiveSlot>>) {
    let status = match slot {
        Some(slot) => SaveStatus {
            slot: Some(slot.name.clone()),
            slot_id: Some(slot.id.0.clone()),
            autosave_secs: slot.autosave_secs,
            ..Default::default()
        },
        None => SaveStatus::default(),
    };
    commands.spawn((status, Replicated));
}

/// The background writer, and what is asked of it.
#[derive(Resource)]
pub struct SaveWorker {
    running: Option<Running>,
    /// A save asked for while another is written, made when it is done.
    queued: Option<SaveReason>,
    last_autosave: Instant,
    last_day: Option<u64>,
    /// The last save's numbers, for logs and measurements.
    pub last: Option<SaveTimings>,
}

impl Default for SaveWorker {
    fn default() -> Self {
        Self {
            running: None,
            queued: None,
            last_autosave: Instant::now(),
            last_day: None,
            last: None,
        }
    }
}

struct Running {
    reason: SaveReason,
    tick: u64,
    capture: Duration,
    started: Instant,
    done: std::sync::Mutex<mpsc::Receiver<Result<(u64, SaveInfo, Duration), SaveError>>>,
    thread: std::thread::JoinHandle<()>,
}

/// How long the last save took and how big it was.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SaveTimings {
    /// On the tick, holding up the game.
    pub capture: Duration,
    /// Encoding and compressing, on the writer thread.
    pub encode: Duration,
    /// From capture to written.
    pub total: Duration,
    pub bytes: u64,
}

impl SaveWorker {
    /// Asks for a save; at most one waits while another is written.
    pub fn request(&mut self, reason: SaveReason) {
        self.queued = Some(match (self.queued, reason) {
            (Some(SaveReason::Manual), _) => SaveReason::Manual,
            _ => reason,
        });
    }

    pub fn is_saving(&self) -> bool {
        self.running.is_some()
    }
}

fn is_host(world_players: &Query<&Player>, client: ClientId) -> bool {
    match client {
        ClientId::Server => true,
        ClientId::Client(entity) => world_players
            .get(entity)
            .is_ok_and(|player| player.id == PlayerId(1)),
    }
}

fn receive_save_commands(
    mut commands: MessageReader<FromClient<SaveCommand>>,
    players: Query<&Player>,
    slot: Option<Res<ActiveSlot>>,
    mut status: Option<ResMut<SaveStatus>>,
    mut worker: ResMut<SaveWorker>,
    mut rejections: MessageWriter<ToClients<CommandRejected>>,
) {
    for FromClient { client_id, message } in commands.read() {
        if !is_host(&players, *client_id) {
            net::reject(
                &mut rejections,
                *client_id,
                "Only the host can save the game",
            );
            continue;
        }
        if slot.is_none() {
            net::reject(&mut rejections, *client_id, "This game has no save slot");
            continue;
        }
        match message {
            SaveCommand::SaveNow => worker.request(SaveReason::Manual),
            SaveCommand::SetAutosave { seconds } => {
                if let Some(status) = status.as_mut() {
                    status.autosave_secs = *seconds;
                }
                worker.last_autosave = Instant::now();
            }
        }
    }
}

/// Autosaves by real time, and at each new game day.
fn request_timed_saves(
    clock: Option<Res<GameClock>>,
    status: Option<Res<SaveStatus>>,
    slot: Option<Res<ActiveSlot>>,
    mut worker: ResMut<SaveWorker>,
) {
    let Some(slot) = slot else {
        return;
    };
    if slot.save_at_start && worker.last_day.is_none() {
        worker.request(SaveReason::Autosave);
    }
    let day = clock.map(|clock| clock.day());
    match (worker.last_day, day) {
        (Some(last), Some(day)) if day > last => {
            worker.request(SaveReason::NewDay);
            worker.last_day = Some(day);
        }
        (None, Some(day)) => worker.last_day = Some(day),
        _ => {}
    }
    let interval = status.map_or(slot.autosave_secs, |s| s.autosave_secs);
    if interval > 0 && worker.last_autosave.elapsed() >= Duration::from_secs(interval as u64) {
        worker.request(SaveReason::Autosave);
    }
}

/// Starts the asked-for save, if none is being written: captures the world
/// now and hands it to a writer thread.
fn start_saves(world: &mut World) {
    let ready = {
        let worker = world.resource::<SaveWorker>();
        worker.running.is_none() && worker.queued.is_some()
    };
    if !ready || !world.contains_resource::<ActiveSlot>() {
        return;
    }
    let reason = world.resource_mut::<SaveWorker>().queued.take().unwrap();
    let slot = world.resource::<ActiveSlot>().clone();
    let started = Instant::now();
    let info = save_info(world, Some(reason));
    let tick = info.tick;
    let snapshot = capture(world, info);
    let capture_time = started.elapsed();
    let (tx, rx) = mpsc::channel();
    let thread = std::thread::Builder::new()
        .name("save".into())
        .spawn(move || {
            let begun = Instant::now();
            let info = snapshot.info.clone();
            let result = snapshot.encode().and_then(|bytes| {
                let encode = begun.elapsed();
                slots::write_save(&slot.root, &slot.id, &bytes, reason, &info)
                    .map(|size| (size, info, encode))
            });
            let _ = tx.send(result);
        });
    let thread = match thread {
        Ok(thread) => thread,
        Err(err) => {
            error!("cannot start the save thread: {err}");
            return;
        }
    };
    let mut worker = world.resource_mut::<SaveWorker>();
    if reason == SaveReason::Autosave {
        worker.last_autosave = Instant::now();
    }
    worker.running = Some(Running {
        reason,
        tick,
        capture: capture_time,
        started,
        done: std::sync::Mutex::new(rx),
        thread,
    });
    if let Some(mut status) = world.get_resource_mut::<SaveStatus>() {
        status.saving = true;
    }
}

/// Picks up a finished save: the status, a message to every client, a log line.
fn finish_saves(world: &mut World) {
    let finished = {
        let mut worker = world.resource_mut::<SaveWorker>();
        let Some(running) = worker.running.as_ref() else {
            return;
        };
        let received = running.done.lock().map(|rx| rx.try_recv());
        match received.unwrap_or(Err(mpsc::TryRecvError::Disconnected)) {
            Ok(result) => Some((worker.running.take().unwrap(), result)),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some((
                worker.running.take().unwrap(),
                Err(SaveError::Io("the save thread stopped".into())),
            )),
        }
    };
    if let Some((running, result)) = finished {
        let Running {
            reason,
            tick,
            capture,
            started,
            thread,
            ..
        } = running;
        let _ = thread.join();
        report_save(world, reason, tick, capture, started, result);
    }
}

fn report_save(
    world: &mut World,
    reason: SaveReason,
    tick: u64,
    capture: Duration,
    started: Instant,
    result: Result<(u64, SaveInfo, Duration), SaveError>,
) {
    let total = started.elapsed();
    let message = match &result {
        Ok((bytes, info, encode)) => {
            let timings = SaveTimings {
                capture,
                encode: *encode,
                total,
                bytes: *bytes,
            };
            info!(
                "{}: {} ({} KB; capture {:.1} ms, total {:.0} ms)",
                reason.label(),
                info.summary,
                bytes / 1024,
                capture.as_secs_f64() * 1000.0,
                total.as_secs_f64() * 1000.0
            );
            world.resource_mut::<SaveWorker>().last = Some(timings);
            if let Some(mut status) = world.get_resource_mut::<SaveStatus>() {
                status.saving = false;
                status.last_saved_at = Some(info.saved_at);
                status.last_saved_tick = Some(tick);
                status.last_error = None;
            }
            Ok(*bytes)
        }
        Err(err) => {
            error!("saving failed: {err}");
            if let Some(mut status) = world.get_resource_mut::<SaveStatus>() {
                status.saving = false;
                status.last_error = Some(err.to_string());
            }
            Err(err.to_string())
        }
    };
    world.write_message(ToClients {
        targets: SendTargets::All,
        message: SaveFinished {
            reason,
            tick,
            result: message,
        },
    });
}

/// Saves now on this thread, waiting for any save being written first: for
/// a server that is stopping. Does nothing without an [`ActiveSlot`].
pub fn save_blocking(world: &mut World, reason: SaveReason) -> Option<Result<u64, SaveError>> {
    let slot = world.get_resource::<ActiveSlot>()?.clone();
    if let Some(running) = world.resource_mut::<SaveWorker>().running.take() {
        let result = running
            .done
            .lock()
            .ok()
            .and_then(|rx| rx.recv().ok())
            .unwrap_or_else(|| Err(SaveError::Io("the save thread stopped".into())));
        let _ = running.thread.join();
        report_save(
            world,
            running.reason,
            running.tick,
            running.capture,
            running.started,
            result,
        );
    }
    let started = Instant::now();
    let info = save_info(world, Some(reason));
    let tick = info.tick;
    let snapshot = capture(world, info.clone());
    let capture_time = started.elapsed();
    let result = snapshot.encode().and_then(|bytes| {
        let encode = started.elapsed() - capture_time;
        slots::write_save(&slot.root, &slot.id, &bytes, reason, &info)
            .map(|size| (size, info, encode))
    });
    let outcome = result
        .as_ref()
        .map(|(size, ..)| *size)
        .map_err(Clone::clone);
    report_save(world, reason, tick, capture_time, started, result);
    Some(outcome)
}

/// Waits for a save being written to finish and reports it: for tests and
/// tools that save and then read the slot.
pub fn wait_for_saves(world: &mut World) {
    if let Some(running) = world.resource_mut::<SaveWorker>().running.take() {
        let result = running
            .done
            .lock()
            .ok()
            .and_then(|rx| rx.recv().ok())
            .unwrap_or_else(|| Err(SaveError::Io("the save thread stopped".into())));
        let _ = running.thread.join();
        report_save(
            world,
            running.reason,
            running.tick,
            running.capture,
            running.started,
            result,
        );
    }
}

// ---------------------------------------------------------------------------
// Helpers for sections

/// A clone of `entity`'s `C`, if it has one.
pub fn get<C: Component + Clone>(world: &World, entity: Entity) -> Option<C> {
    world.get::<C>(entity).cloned()
}

/// Gives `entity` exactly the saved `C`: inserted when `Some`, removed when
/// `None` (a default added by an observer when the entity was restored).
pub fn put<C: Component>(world: &mut World, entity: Entity, value: Option<C>) {
    let Ok(mut entity) = world.get_entity_mut(entity) else {
        return;
    };
    match value {
        Some(value) => {
            entity.insert(value);
        }
        None => {
            if entity.contains::<C>() {
                entity.remove::<C>();
            }
        }
    }
}

/// Every entity with `C`, in entity order, so captures are the same twice.
pub fn entities_with<C: Component>(world: &mut World) -> Vec<Entity> {
    let mut entities: Vec<Entity> = world
        .query_filtered::<Entity, With<C>>()
        .iter(world)
        .collect();
    entities.sort();
    entities
}

/// Every entity whose `C` names an id today's data does not have, in entity
/// order, with that id: `id` reads the id from the component and `known`
/// looks it up. For [`Section::reconcile`].
pub fn naming_unknown<C: Component>(
    world: &mut World,
    id: impl Fn(&C) -> &str,
    known: impl Fn(&protocol::defs::GameData, &str) -> bool,
) -> Vec<(Entity, String)> {
    if !world.contains_resource::<protocol::defs::GameData>() {
        return Vec::new();
    }
    world.resource_scope(|world, data: Mut<protocol::defs::GameData>| {
        let mut found: Vec<(Entity, String)> = world
            .query::<(Entity, &C)>()
            .iter(world)
            .filter(|(_, component)| !known(&data, id(component)))
            .map(|(entity, component)| (entity, id(component).to_owned()))
            .collect();
        found.sort();
        found
    })
}

/// The state of a seeded random source, to save.
pub fn rng_state(rng: &fastrand::Rng) -> u64 {
    rng.get_seed()
}

/// A random source that goes on from a saved state.
pub fn rng_from(state: u64) -> fastrand::Rng {
    let mut rng = fastrand::Rng::with_seed(0);
    rng.seed(state);
    rng
}

/// Replaces a resource that must already exist, or says it is missing.
pub fn replace<R: Resource<Mutability = bevy::ecs::component::Mutable>>(
    world: &mut World,
    value: R,
) -> Result<(), String> {
    match world.get_resource_mut::<R>() {
        Some(mut current) => {
            *current = value;
            Ok(())
        }
        None => Err(format!("the world has no {}", std::any::type_name::<R>())),
    }
}
#[cfg(test)]
mod tests;
