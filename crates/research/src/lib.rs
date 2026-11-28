//! Research: points, projects, the things they unlock, and the modifiers they grant.
//!
//! Shared types live in `protocol::research`; this crate registers them and
//! owns the rules. Everything here runs on the server only, in
//! [`ResearchSystems`] on the fixed tick, after the profile.
//!
//! - **Points.** Every working `research_bench` makes points while research
//!   is funded: [`tuning::points_per_bench_day`] at the port's [`Funding`],
//!   the best bench in full and each further one [`tuning::BENCH_FALLOFF`]
//!   times the one before, times `Factor::ResearchSpeed`. A staffed bench
//!   will work faster ([`rules::bench_speed`]) once researchers exist.
//! - **Funding** costs [`tuning::cost_per_day`] while at least one bench
//!   stands. It runs up by the tick and is paid every game hour through a
//!   [`MoneyRequest`] ([`money::request`]), which the economy answers and
//!   books. A payment the wallet cannot cover stops points until one goes
//!   through. With no economy in the app, research costs nothing.
//! - **Projects.** Points go to the active project, or are banked while
//!   none is active. When it completes, the next available project in the
//!   queue starts and gets the overflow. Completion is announced to clients
//!   with [`ResearchCompleted`].
//! - **Effects** are applied in `research.ron` order: [`Modifiers`] and
//!   [`PortCapabilities`] are published for other crates, [`ObjectUnlocks`]
//!   for the build menu and [`RoomUnlocks`] for the room tool. Research
//!   quality for room types (`Effect::RoomQuality`) is fed to every room of
//!   the type with [`SetRoomQuality`].
//! - **Locks.** An object a non-planned project unlocks, or one a port class
//!   unlocks, cannot be built before: the [`BuildRequest`] hook refuses it
//!   with "Needs research: ...". Room types work the same way through the
//!   rooms crate's [`RoomRequest`] hook: designating a locked type, or
//!   changing a room to one, is refused. Objects and room types no rule
//!   mentions are never locked. Commands the server issues itself are
//!   exempt, and `TRASHPORT_UNLOCK_ALL=1` turns the locks off; see
//!   [`ResearchRules`].
//!
//! Tuning values are in [`tuning`].

pub mod money;
pub mod rules;
mod save;
pub mod tuning;

use std::collections::{BTreeMap, HashMap};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy_replicon::prelude::*;
use build::{BuildChange, BuildRequest};
use net::is_server;
use protocol::build::PlacedObject;
use protocol::clock::{GameClock, TICKS_PER_DAY};
use protocol::defs::{GameData, ObjectKind};
use protocol::economy::Money;
use protocol::feedback::CommandRejected;
use protocol::profile::{ClassRank, PortProfile};
use protocol::research::{
    Factor, Funding, Modifiers, MoneyOutcome, MoneyReason, MoneyRequest, ObjectUnlocks,
    PortCapabilities, ProjectStatus, ResearchCommand, ResearchCompleted, ResearchState,
    RoomUnlocks,
};
use protocol::rooms::{QualitySource, RoomId, SetRoomQuality};
use protocol::wear::OutOfOrder;
use rooms::{RoomAction, RoomRequest, Rooms};

pub struct ResearchPlugin;

/// The research systems in [`clock::SimSet::Late`]. The profile crate runs its
/// own before these.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ResearchSystems;

impl Plugin for ResearchPlugin {
    fn build(&self, app: &mut App) {
        // An app may insert its own rules first, such as a sandbox game.
        if !app.world().contains_resource::<ResearchRules>() {
            app.insert_resource(ResearchRules::from_env());
        }
        ::save::SaveAppExt::add_save_section::<save::ResearchSection>(app);
        app.replicate_resource::<ResearchState>()
            .replicate_resource::<Modifiers>()
            .replicate_resource::<PortCapabilities>()
            .replicate_resource::<ObjectUnlocks>()
            .replicate_resource::<RoomUnlocks>()
            .add_client_message::<ResearchCommand>(Channel::Ordered)
            .add_server_message::<ResearchCompleted>(Channel::Ordered)
            // Registered by the rooms crate too; either may come first.
            .add_message::<SetRoomQuality>()
            .init_resource::<Lab>()
            .init_resource::<QualitySent>()
            .add_observer(refuse_locked_objects)
            .add_observer(refuse_locked_rooms)
            .add_systems(Startup, open_lab.run_if(is_server))
            .add_systems(
                Update,
                (receive_research_commands, publish_changes)
                    .chain()
                    .in_set(clock::CommandStep::Research)
                    .run_if(is_server),
            )
            .configure_sets(
                FixedUpdate,
                ResearchSystems
                    .in_set(clock::SimStep::Standing),
            )
            .add_systems(
                FixedUpdate,
                (
                    count_benches,
                    pay_for_funding,
                    make_points,
                    advance_projects,
                    publish_periodically,
                    feed_room_quality,
                )
                    .chain()
                    .in_set(ResearchSystems),
            );
    }
}

/// Server-side switches for the build lock.
#[derive(Resource, Clone, Debug)]
pub struct ResearchRules {
    /// Refuse to build objects whose research or class is not reached.
    pub enforce_locks: bool,
    /// Let commands the server issues itself (`ClientId::Server`: scripted
    /// setups, tests, tools) build locked objects. Players' commands are
    /// always held to the locks.
    pub exempt_server: bool,
}

impl Default for ResearchRules {
    fn default() -> Self {
        Self {
            enforce_locks: true,
            exempt_server: true,
        }
    }
}

impl ResearchRules {
    /// The default rules, with locks off when `TRASHPORT_UNLOCK_ALL` is set
    /// to anything but `0`: for demos and screenshots that build everything.
    pub fn from_env() -> Self {
        let unlock_all =
            std::env::var("TRASHPORT_UNLOCK_ALL").is_ok_and(|v| !v.is_empty() && v != "0");
        Self {
            enforce_locks: !unlock_all,
            ..default()
        }
    }
}

// ---------------------------------------------------------------------------
// The lab

/// The authoritative research state, server only. Published to the
/// replicated [`ResearchState`] at [`tuning::PUBLISH_TICKS`] and on change.
#[derive(Resource, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Lab {
    pub funding: Funding,
    /// Points banked, not yet in a project.
    pub points: f64,
    /// Points in projects not yet completed.
    pub progress: BTreeMap<String, f64>,
    pub active: Option<String>,
    pub queue: Vec<String>,
    /// In completion order.
    pub completed: Vec<String>,
    /// Funding run up since the last payment, in hundredths of a credit.
    pub owed: f64,
    /// The last payment failed; no points until one goes through.
    pub unpaid: bool,
    /// Speed of every working bench.
    pub bench_speeds: Vec<f32>,
    pub points_per_day: f64,
    /// Something clients should see has changed.
    pub dirty: bool,
    /// Completed and not yet announced.
    announce: Vec<String>,
}

impl Lab {
    pub fn is_done(&self, project: &str) -> bool {
        self.completed.iter().any(|id| id == project)
    }

    pub fn done_fn(&self) -> impl Fn(&str) -> bool + '_ {
        |id| self.is_done(id)
    }

    /// Whether every queued project's prerequisites are completed, active
    /// or earlier in the queue.
    fn queue_ok(&self, data: &GameData) -> bool {
        self.first_bad_in_queue(data).is_none()
    }

    fn first_bad_in_queue(&self, data: &GameData) -> Option<(usize, String)> {
        for (at, id) in self.queue.iter().enumerate() {
            let Some(def) = data.research.project(id) else {
                return Some((at, id.clone()));
            };
            for req in &def.requires {
                let ahead = self.is_done(req)
                    || self.active.as_deref() == Some(req.as_str())
                    || self.queue[..at].contains(req);
                if !ahead {
                    return Some((at, req.clone()));
                }
            }
        }
        None
    }

    /// Applies a player's command. `class` is the port's class now.
    pub fn apply(
        &mut self,
        command: &ResearchCommand,
        data: &GameData,
        class: ClassRank,
    ) -> Result<(), String> {
        let name = |id: &str| data.research.name(id).to_owned();
        match command {
            ResearchCommand::SetFunding(funding) => {
                if self.funding != *funding {
                    self.funding = *funding;
                    self.dirty = true;
                }
            }
            ResearchCommand::SetActive(None) => {
                if self.active.take().is_some() {
                    self.prune_queue(data);
                    self.dirty = true;
                }
            }
            ResearchCommand::SetActive(Some(id)) => {
                if self.active.as_deref() == Some(id.as_str()) {
                    return Ok(());
                }
                self.check_available(data, id, class)?;
                if let Some(previous) = self.active.take() {
                    self.queue.insert(0, previous);
                }
                self.queue.retain(|queued| queued != id);
                self.active = Some(id.clone());
                // Anything queued only behind the project just set aside
                // still has it ahead, so the queue stays valid.
                self.dirty = true;
            }
            ResearchCommand::Enqueue(id) => {
                let def = data
                    .research
                    .project(id)
                    .ok_or_else(|| format!("No research project `{id}`"))?;
                if self.active.as_deref() == Some(id.as_str()) {
                    return Err(format!("{} is already being researched", def.name));
                }
                if self.queue.contains(id) {
                    return Err(format!("{} is already queued", def.name));
                }
                match rules::project_status(data, def, &self.done_fn(), class) {
                    ProjectStatus::Available | ProjectStatus::NeedsPrerequisites(_) => {}
                    status => return Err(refusal(data, def, &status)),
                }
                self.queue.push(id.clone());
                if let Some((_, missing)) = self.first_bad_in_queue(data) {
                    self.queue.pop();
                    return Err(format!(
                        "{} needs research: {} first",
                        def.name,
                        name(&missing)
                    ));
                }
                self.dirty = true;
            }
            ResearchCommand::Dequeue(id) => {
                if !self.queue.contains(id) {
                    return Err(format!("{} is not queued", name(id)));
                }
                self.queue.retain(|queued| queued != id);
                self.prune_queue(data);
                self.dirty = true;
            }
            ResearchCommand::MoveInQueue { project, index } => {
                let Some(from) = self.queue.iter().position(|id| id == project) else {
                    return Err(format!("{} is not queued", name(project)));
                };
                let to = (*index).min(self.queue.len() - 1);
                if from == to {
                    return Ok(());
                }
                let before = self.queue.clone();
                let id = self.queue.remove(from);
                self.queue.insert(to, id);
                if let Some((at, missing)) = self.first_bad_in_queue(data) {
                    let blocked = self.queue[at].clone();
                    self.queue = before;
                    return Err(format!(
                        "{} cannot go before {}",
                        name(&blocked),
                        name(&missing)
                    ));
                }
                self.dirty = true;
            }
            ResearchCommand::ClearQueue => {
                if !self.queue.is_empty() {
                    self.queue.clear();
                    self.dirty = true;
                }
            }
        }
        debug_assert!(self.queue_ok(data));
        Ok(())
    }

    /// Drops queued projects that no longer have their prerequisites ahead.
    fn prune_queue(&mut self, data: &GameData) {
        while let Some((at, _)) = self.first_bad_in_queue(data) {
            self.queue.remove(at);
        }
    }

    fn check_available(&self, data: &GameData, id: &str, class: ClassRank) -> Result<(), String> {
        let def = data
            .research
            .project(id)
            .ok_or_else(|| format!("No research project `{id}`"))?;
        match rules::project_status(data, def, &self.done_fn(), class) {
            ProjectStatus::Available => Ok(()),
            status => Err(refusal(data, def, &status)),
        }
    }

    /// Puts banked points into the active project, completes it if it has
    /// enough, and starts the next from the queue. Returns the projects
    /// completed.
    pub fn advance(&mut self, data: &GameData, class: ClassRank) -> Vec<String> {
        let mut completed = Vec::new();
        loop {
            if self.active.is_none() {
                let next = self.queue.iter().position(|id| {
                    data.research.project(id).is_some_and(|def| {
                        rules::project_status(data, def, &self.done_fn(), class)
                            == ProjectStatus::Available
                    })
                });
                if let Some(at) = next {
                    self.active = Some(self.queue.remove(at));
                    self.dirty = true;
                }
            }
            let Some(active) = self.active.clone() else {
                break;
            };
            let Some(def) = data.research.project(&active) else {
                self.active = None;
                continue;
            };
            let progress = self.progress.entry(active.clone()).or_insert(0.0);
            *progress += std::mem::take(&mut self.points);
            if *progress + 1e-9 < def.cost as f64 {
                break;
            }
            self.points = (*progress - def.cost as f64).max(0.0);
            self.progress.remove(&active);
            self.active = None;
            self.completed.push(active.clone());
            self.announce.push(active.clone());
            completed.push(active);
            self.dirty = true;
        }
        completed
    }

    /// The replicated view of the lab.
    pub fn snapshot(&self, data: &GameData, class: ClassRank) -> ResearchState {
        let round = |x: f64| ((x * 100.0).round() / 100.0) as f32;
        let has_bench = !self.bench_speeds.is_empty();
        ResearchState {
            funding: self.funding,
            unpaid: self.unpaid,
            benches: self.bench_speeds.len() as u32,
            points: round(self.points),
            points_per_day: round(self.points_per_day),
            cost_per_day: if has_bench {
                tuning::cost_per_day(self.funding)
            } else {
                Money::ZERO
            },
            active: self.active.clone(),
            queue: self.queue.clone(),
            completed: self.completed.clone(),
            progress: self
                .progress
                .iter()
                .map(|(id, points)| (id.clone(), round(*points)))
                .collect(),
            status: rules::statuses(data, &self.done_fn(), class),
        }
    }
}

/// Why a project cannot be researched, for the player.
fn refusal(
    data: &GameData,
    def: &protocol::research::ProjectDef,
    status: &ProjectStatus,
) -> String {
    match status {
        ProjectStatus::Completed => format!("{} is already researched", def.name),
        ProjectStatus::Planned => format!("{} is coming later", def.name),
        ProjectStatus::NeedsClass(class) => format!(
            "{} needs port class: {}",
            def.name,
            data.profile.class_name(*class)
        ),
        ProjectStatus::NeedsPrerequisites(missing) => {
            let names: Vec<&str> = missing.iter().map(|id| data.research.name(id)).collect();
            format!("{} needs research: {}", def.name, names.join(", "))
        }
        ProjectStatus::Available => String::new(),
    }
}

/// The port's class, the first if the profile is not there.
pub fn current_class(profile: Option<&PortProfile>) -> ClassRank {
    profile.map_or(ClassRank::FIRST, |profile| profile.class)
}

// ---------------------------------------------------------------------------
// Systems

/// Checks the data and spawns the replicated resources for a new game.
fn open_lab(mut commands: Commands, data: Res<GameData>, mut lab: ResMut<Lab>) {
    if let Err(err) = rules::validate(&data) {
        panic!("research.ron: {err}");
    }
    let state = lab.snapshot(&data, ClassRank::FIRST);
    let (modifiers, capabilities) = rules::granted(&data, &lab.done_fn());
    let unlocks = rules::object_unlocks(&data, &lab.done_fn(), ClassRank::FIRST);
    let room_unlocks = rules::room_unlocks(&data, &lab.done_fn(), ClassRank::FIRST);
    commands.spawn((state, Replicated));
    commands.spawn((modifiers, Replicated));
    commands.spawn((capabilities, Replicated));
    commands.spawn((unlocks, Replicated));
    commands.spawn((room_unlocks, Replicated));
    lab.dirty = false;
}

/// Counts working research benches.
fn count_benches(
    objects: Query<&PlacedObject, Without<OutOfOrder>>,
    data: Res<GameData>,
    mut lab: ResMut<Lab>,
) {
    let mut speeds: Vec<f32> = objects
        .iter()
        .filter(|object| {
            data.object(&object.def).map(|def| def.kind) == Some(ObjectKind::ResearchBench)
        })
        .map(|_| {
            // A staffed bench works faster. Set this when researchers exist
            // as a staff role and one is working at this bench.
            let staffed = false;
            rules::bench_speed(staffed)
        })
        .collect();
    speeds.sort_by(|a, b| b.total_cmp(a));
    if lab.bench_speeds != speeds {
        lab.bench_speeds = speeds;
        lab.dirty = true;
    }
}

/// Pays what funding has run up, once a game hour, or every tick while the
/// last payment failed.
fn pay_for_funding(world: &mut World) {
    let now = world.resource::<GameClock>().tick;
    let lab = world.resource::<Lab>();
    let due = now.is_multiple_of(tuning::CHARGE_TICKS) || lab.unpaid;
    if !due || lab.owed < 1.0 {
        return;
    }
    let amount = Money(lab.owed.floor() as i64);
    // Nobody owns a wallet in this app: research is free.
    let paid = money::request(
        world,
        MoneyRequest::charge(amount, MoneyReason::ResearchFunding),
    ) != MoneyOutcome::CannotAfford;
    let mut lab = world.resource_mut::<Lab>();
    if paid {
        lab.owed -= amount.0 as f64;
    }
    if lab.unpaid == paid {
        lab.unpaid = !paid;
        lab.dirty = true;
    }
}

/// Makes this tick's points and runs up this tick's funding.
fn make_points(mut lab: ResMut<Lab>, modifiers: Option<Res<Modifiers>>) {
    let speed = modifiers.map_or(1.0, |m| m.get(Factor::ResearchSpeed));
    let per_day = rules::points_per_day(lab.funding, &lab.bench_speeds, speed) as f64;
    if lab.points_per_day != per_day {
        lab.points_per_day = per_day;
        lab.dirty = true;
    }
    if lab.unpaid || lab.bench_speeds.is_empty() || lab.funding == Funding::Off {
        return;
    }
    lab.points += per_day / TICKS_PER_DAY as f64;
    lab.owed += tuning::cost_per_day(lab.funding).0 as f64 / TICKS_PER_DAY as f64;
}

fn advance_projects(
    data: Res<GameData>,
    profile: Option<Res<PortProfile>>,
    mut lab: ResMut<Lab>,
    mut announce: MessageWriter<ToClients<ResearchCompleted>>,
) {
    let class = current_class(profile.as_deref());
    for id in lab.advance(&data, class) {
        info!("research completed: {}", data.research.name(&id));
    }
    for project in std::mem::take(&mut lab.announce) {
        announce.write(ToClients {
            targets: SendTargets::All,
            message: ResearchCompleted {
                name: data.research.name(&project).to_owned(),
                project,
            },
        });
    }
}

/// The replicated resources the lab publishes.
#[derive(SystemParam)]
struct Published<'w> {
    data: Res<'w, GameData>,
    profile: Option<Res<'w, PortProfile>>,
    lab: ResMut<'w, Lab>,
    state: Option<ResMut<'w, ResearchState>>,
    modifiers: Option<ResMut<'w, Modifiers>>,
    capabilities: Option<ResMut<'w, PortCapabilities>>,
    unlocks: Option<ResMut<'w, ObjectUnlocks>>,
    room_unlocks: Option<ResMut<'w, RoomUnlocks>>,
}

impl Published<'_> {
    fn publish(&mut self) {
        let class = current_class(self.profile.as_deref());
        {
            let lab = &*self.lab;
            let done = lab.done_fn();
            let (modifiers, capabilities) = rules::granted(&self.data, &done);
            if let Some(state) = self.state.as_mut() {
                state.set_if_neq(lab.snapshot(&self.data, class));
            }
            if let Some(current) = self.modifiers.as_mut() {
                current.set_if_neq(modifiers);
            }
            if let Some(current) = self.capabilities.as_mut() {
                current.set_if_neq(capabilities);
            }
            if let Some(current) = self.unlocks.as_mut() {
                current.set_if_neq(rules::object_unlocks(&self.data, &done, class));
            }
            if let Some(current) = self.room_unlocks.as_mut() {
                current.set_if_neq(rules::room_unlocks(&self.data, &done, class));
            }
        }
        self.lab.dirty = false;
    }
}

fn publish_periodically(clock: Res<GameClock>, mut published: Published) {
    if published.lab.dirty || clock.tick.is_multiple_of(tuning::PUBLISH_TICKS) {
        published.publish();
    }
}

/// Publishes command results at once, so they show while paused.
fn publish_changes(mut published: Published) {
    if published.lab.dirty {
        published.publish();
    }
}

fn receive_research_commands(
    mut received: MessageReader<FromClient<ResearchCommand>>,
    data: Res<GameData>,
    profile: Option<Res<PortProfile>>,
    mut lab: ResMut<Lab>,
    mut rejections: MessageWriter<ToClients<CommandRejected>>,
) {
    let class = current_class(profile.as_deref());
    for FromClient { client_id, message } in received.read() {
        if let Err(reason) = lab.apply(message, &data, class) {
            debug!("rejected {message:?}: {reason}");
            net::reject(&mut rejections, *client_id, reason);
        }
    }
}

/// Refuses to build an object that is still locked.
fn refuse_locked_objects(
    mut request: On<BuildRequest>,
    rules: Res<ResearchRules>,
    lab: Res<Lab>,
    profile: Option<Res<PortProfile>>,
    data: Res<GameData>,
) {
    if !rules.enforce_locks || (rules.exempt_server && request.client == ClientId::Server) {
        return;
    }
    let class = current_class(profile.as_deref());
    let done = lab.done_fn();
    let lock = request.plan.changes.iter().find_map(|change| match change {
        BuildChange::SpawnObject(object) => rules::object_lock(&data, &object.def, &done, class),
        _ => None,
    });
    if let Some(lock) = lock {
        request
            .event_mut()
            .refuse(lock.reason(&data.research, &data.profile));
    }
}

/// Refuses to designate a room of a locked type, or to change a room to one.
/// Rooms already standing keep working when the rules change.
fn refuse_locked_rooms(
    mut request: On<RoomRequest>,
    rules: Res<ResearchRules>,
    lab: Res<Lab>,
    profile: Option<Res<PortProfile>>,
    data: Res<GameData>,
) {
    if !rules.enforce_locks || (rules.exempt_server && request.client == ClientId::Server) {
        return;
    }
    if !matches!(request.plan.action, RoomAction::Create | RoomAction::Retype) {
        return;
    }
    let class = current_class(profile.as_deref());
    if let Some(lock) = rules::room_lock(&data, &request.plan.kind, &lab.done_fn(), class) {
        let name = data
            .room_type(&request.plan.kind)
            .map_or_else(|| request.plan.kind.clone(), |def| def.name.clone());
        let reason = lock.reason(&data.research, &data.profile);
        request.event_mut().refuse(format!("{name}: {reason}"));
    }
}

/// What research's room quality has been sent to each room. Server only; a
/// resource so a save keeps it.
#[derive(Resource, Default)]
pub(crate) struct QualitySent(pub(crate) HashMap<RoomId, i16>);

/// Feeds research's quality points to every room of a type a completed
/// project improves, when a room is new, changes type, or research changes.
fn feed_room_quality(
    data: Res<GameData>,
    lab: Res<Lab>,
    rooms: Option<Res<Rooms>>,
    mut quality: MessageWriter<SetRoomQuality>,
    mut sent: ResMut<QualitySent>,
) {
    let Some(rooms) = rooms else {
        return;
    };
    let points = rules::room_quality(&data, &lab.done_fn());
    for room in rooms.iter() {
        let want = points.get(room.kind()).copied().unwrap_or(0);
        let had = sent.0.get(&room.id()).copied().unwrap_or(0);
        if want != had {
            quality.write(SetRoomQuality {
                room: room.id(),
                source: QualitySource::Research,
                points: want,
            });
            sent.0.insert(room.id(), want);
        }
    }
    if sent.0.len() > rooms.len() {
        sent.0.retain(|id, _| rooms.get(*id).is_some());
    }
}

#[cfg(test)]
mod tests;
