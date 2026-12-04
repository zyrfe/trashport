//! Everything that walks: staff and visitors, their needs, and what they do
//! about them. Ship crew, passengers on a layover, and hired staff.
//!
//! Shared types live in `protocol::peons`; this crate registers them and
//! owns the rules. Everything here runs on the server only, in
//! [`PeonsSystems`] on the fixed tick.
//!
//! # How a peon decides
//!
//! Each peon has a server-only [`Brain`] holding one [`Task`] at a time.
//! Tasks are small, reusable steps: walk to a shop, wait in its queue, buy,
//! rest on a seat, stroll, go home, board, do a job, visit a room, serve at
//! a post. When a task ends the peon is back at [`Task::Think`], and its
//! role's planner picks the next one. At most [`tuning::THINKS_PER_TICK`]
//! peons plan in one tick; the rest wait a tick, so a crowd does not all
//! replan at once.
//!
//! - **Visitors** (crew and passengers) use [`customers::plan`]: the most
//!   pressing of six needs ([`needs`]) at the best room or loose object for
//!   it, then for crew a rest or a stroll and home, for passengers strolling
//!   with their group until their layover ends. Room visits are in
//!   [`visit`].
//! - **Staff** use [`staff::plan_staff`]: pay, then fatigue (a break, in a
//!   staff room if there is one), then for janitors and technicians the best
//!   job on the board, for clerks and cooks their post in their room
//!   ([`roomstaff`]), then wait by a locker.
//!
//! Objects advertise what they satisfy through their stock and tags: a peon
//! who needs [`Need::Thirst`] looks for objects with drinks on the shelf.
//! Objects carrying [`protocol::wear::OutOfOrder`] are skipped. Price limits
//! come from `economy`, lowered a little for every time the customer was
//! disgusted on the way ([`senses`]).
//!
//! # What is going on in rooms
//!
//! [`life::RoomLife`] holds who serves at which counter, the cooks at their
//! grills, customers per room, the meals on order and the passengers'
//! groups, rebuilt each tick from what everyone is doing. Seats, single-use
//! objects (toilets, sinks, arcade cabinets, shelves being browsed), staff
//! posts and places in line are claimed in [`Claims`] and kept only while
//! the claimant's task names them ([`Task::seat`] and friends), so a claim
//! is released on every way out of a task.
//!
//! # Queues
//!
//! Peons waiting for the same object stand in a line back from its `use`
//! socket, one behind another ([`queue`]), and shuffle forward as the front
//! is served. A restroom's line runs out of its entrance.
//!
//! # Walking
//!
//! Routes come from `nav`. A walker remembers the tile path its route
//! follows; when the map changes it checks the rest of that path with
//! [`NavGrid::path_cost`] and replans only if it is broken, at most
//! [`tuning::REPLANS_PER_TICK`] walkers a tick. A step between levels is a
//! straight walk between the two tile centres, flat for the first and last
//! half tile and climbing in between. Staff walk at the species' speed
//! times `Factor::StaffWalkSpeed`.
//!
//! # Safety nets
//!
//! A peon never gets stuck: every task has a timeout
//! ([`tuning::TASK_TIMEOUT_TICKS`]), a target that disappears sends the peon
//! back to thinking, failing to find a route home makes it walk straight
//! there, a peon on an unwalkable tile (a ship docked over it) looks as far
//! as it takes for a way out ([`tuning::ESCAPE_RADIUS`]), and visitors whose
//! ship is gone are removed.
//!
//! # Talking to ships
//!
//! The `ships` crate triggers [`SpawnCrew`], [`SpawnPassengers`],
//! [`RecallCrew`] and [`ShipLeaving`]; this crate triggers [`CrewBoarded`]
//! and [`PassengerBoarded`] when a visitor is back aboard.
//!
//! # Talking to rooms and the mess systems
//!
//! Room staff counts go to the `rooms` crate as `SetRoomStaff`. Finishing
//! with a toilet, sink, seat, arcade cabinet or jukebox raises
//! [`ObjectUsed`].
//!
//! Tuning values are in [`tuning`].

pub mod customers;
pub mod life;
pub mod needs;
pub mod queue;
mod crowd;
pub mod roomstaff;
mod save;
pub mod senses;
pub mod staff;
pub mod tuning;
pub mod visit;

use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy_replicon::prelude::*;
use build::{ObjectIndex, ObjectKey};
use content::{ModelMetas, Pose, yaw_towards};
use economy::{
    Choice, EconomySystems, SaleAt, Till, choose_for_species, has_kind_in_stock, sells_kind,
};
use fields::Fields;
use jobs::{JobBoard, JobsSystems, Worker};
use nav::{NavGrid, NavPath};
use net::Role;
use protocol::build::PlacedObject;
use protocol::clock::{GameClock, TICKS_PER_SECOND};
use protocol::coords::{LEVEL_HEIGHT, Level, TilePos, level_floor_y};
use protocol::defs::{GameData, ObjectKind, ObjectLayer};
use protocol::economy::{GoodKind, Stock};
use protocol::jobs::JobId;
use protocol::peons::{
    Activity, Need, Needs, ObjectUsed, Occupying, Peon, PeonMotion, PeonRole, PeonStatus,
    SpeciesDef, StaffCommand, StaffId, StaffMember, StaffRoster, Thought,
};
use protocol::pests::Nest;
use protocol::research::{Factor, Modifiers};
use protocol::rooms::{RoomId, RoomNeed};
use protocol::site::Site;
use protocol::wear::OutOfOrder;
use rooms::Rooms;

use crate::life::RoomLife;
use crate::needs::{Mood, Visitor};

pub use staff::{Staff, StaffSystems};

pub struct PeonsPlugin;

/// The peons' systems in [`clock::SimSet::Main`], after the economy and the job
/// board's upkeep.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PeonsSystems;

impl Plugin for PeonsPlugin {
    fn build(&self, app: &mut App) {
        ::save::SaveAppExt::add_save_section::<save::PeonsSection>(app);
        app.replicate::<Peon>()
            .replicate::<PeonMotion>()
            .replicate::<PeonStatus>()
            .replicate::<StaffMember>()
            .replicate::<Occupying>()
            .replicate::<protocol::rooms::RestroomOccupied>()
            .replicate_resource::<StaffRoster>()
            .replicate_resource::<protocol::peons::QueueLanes>()
            .add_client_message::<protocol::peons::QueuePaint>(Channel::Ordered)
            .add_client_message::<StaffCommand>(Channel::Ordered)
            .add_message::<ObjectUsed>()
            .init_resource::<PeonRng>()
            .init_resource::<PeonSerials>()
            .init_resource::<Claims>()
            .init_resource::<RoomLife>()
            .init_resource::<staff::Payroll>()
            .init_resource::<staff::StaffRng>()
            .add_observer(spawn_crew)
            .add_observer(spawn_passengers)
            .add_observer(recall_crew)
            .add_observer(leave_moved_equipment)
            .add_observer(remove_left_behind)
            .add_systems(Startup, (staff::open_roster, queue::open_lanes).run_if(net::is_server))
            .add_systems(
                Update,
                (staff::receive_staff_commands, queue::receive_paint)
                    .in_set(clock::CommandStep::Staff)
                    .run_if(net::is_server),
            )
            .configure_sets(
                FixedUpdate,
                (
                    StaffSystems
                        .in_set(clock::SimStep::Trade)
                        .before(EconomySystems),
                    PeonsSystems
                        .in_set(clock::SimStep::Trade)
                        .after(EconomySystems)
                        .after(JobsSystems),
                ),
            )
            .add_systems(FixedUpdate, staff::run_payroll.in_set(StaffSystems))
            .add_systems(
                FixedUpdate,
                (
                    prune_claims,
                    roomstaff::assign_room_staff,
                    run_peons,
                    publish_restroom_occupancy,
                    roomstaff::report_room_staff,
                    roomstaff::mark_operated,
                    staff::update_roster,
                )
                    .chain()
                    .in_set(PeonsSystems),
            );
    }
}

// ---------------------------------------------------------------------------
// Events with ships

/// Brings one crew member of `ship` ashore at `ramp`. They return there to
/// board. Triggered by `ships`.
#[derive(Event, Clone, Copy, Debug)]
pub struct SpawnCrew {
    pub ship: Entity,
    pub ramp: Pose,
}

/// Brings a group of `count` passengers of `ship` ashore at `ramp`, one
/// after another. They keep together where they can, use the port's rooms,
/// and start back for the ramp at tick `until` (the layover the ship gives
/// them), or earlier if they run out of things to do. Triggered by `ships`,
/// once per group; a group is usually 1 to 4.
#[derive(Event, Clone, Copy, Debug)]
pub struct SpawnPassengers {
    pub ship: Entity,
    pub ramp: Pose,
    pub count: u8,
    pub until: u64,
}

/// Calls the crew and passengers of `ship` back aboard now. Triggered by
/// `ships`.
#[derive(Event, Clone, Copy, Debug)]
pub struct RecallCrew {
    pub ship: Entity,
}

/// `ship` is leaving; crew and passengers still ashore are left behind and
/// removed. Triggered by `ships`.
#[derive(Event, Clone, Copy, Debug)]
pub struct ShipLeaving {
    pub ship: Entity,
}

/// A crew member went up the ramp of `ship` and is aboard. Triggered by
/// this crate just before the peon is despawned.
#[derive(Event, Clone, Copy, Debug)]
pub struct CrewBoarded {
    pub ship: Entity,
    pub peon: Entity,
}

/// A passenger went up the ramp of `ship` and is aboard. Triggered by this
/// crate just before the peon is despawned, like [`CrewBoarded`].
#[derive(Event, Clone, Copy, Debug)]
pub struct PassengerBoarded {
    pub ship: Entity,
    pub peon: Entity,
}

// ---------------------------------------------------------------------------
// State

/// The peons' random source. Seeded, so runs repeat.
#[derive(Resource)]
pub struct PeonRng(pub fastrand::Rng);

/// Counts everyone who has come ashore or been hired, to number each
/// [`Brain::serial`]. Server only.
#[derive(Resource, Default, Debug)]
pub struct PeonSerials(pub u64);

impl PeonSerials {
    /// The next number.
    pub fn take_next(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }
}

impl Default for PeonRng {
    fn default() -> Self {
        Self(fastrand::Rng::with_seed(tuning::SEED))
    }
}

impl PeonRng {
    /// The source seeded with `seed` mixed into the usual one, for runs of
    /// the same game with different luck.
    pub fn with_seed(seed: u64) -> Self {
        Self(fastrand::Rng::with_seed(tuning::SEED ^ seed))
    }
}

/// Which post a room staff member works.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Station {
    /// A counter's staff side: taking orders and payment.
    Counter,
    /// A cooker's staff side: cooking the room's orders.
    Kitchen,
    /// An `operated` object, such as a Tinkering Bench: working it.
    Bench,
}

/// What a peon is doing. Server only.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Task {
    /// Pick the next task.
    Think,
    /// Stand about until `until`.
    Loiter { until: u64 },
    /// Walking to `object` to buy something for `need`.
    GoShop {
        #[serde(with = "protocol::entity_serde")]
        object: Entity,
        need: Need,
        socket: Pose,
    },
    /// Waiting in line for `object`.
    Queue {
        #[serde(with = "protocol::entity_serde")]
        object: Entity,
        need: Need,
        since: u64,
    },
    /// At `object`, paying, until `until`.
    Buy {
        #[serde(with = "protocol::entity_serde")]
        object: Entity,
        need: Need,
        until: u64,
    },
    /// Walking to seat number `seat` of `object`.
    GoRest {
        #[serde(with = "protocol::entity_serde")]
        object: Entity,
        seat: usize,
    },
    /// Sitting on seat `seat` of `object` until `until`.
    Rest {
        #[serde(with = "protocol::entity_serde")]
        object: Entity,
        seat: usize,
        until: u64,
    },
    /// Strolling somewhere nearby.
    Wander,
    /// Walking back to the home spot (the ship's ramp).
    GoHome,
    /// Going up the ramp, until `until`.
    Board { until: u64 },
    /// Visitor: a visit to `room` for `need`, at `stage`. A visit to a loose
    /// object outside any room has [`RoomId::NONE`].
    Visit {
        room: RoomId,
        need: Need,
        stage: visit::Stage,
    },
    /// Staff: walking in from where they were hired.
    Arrive,
    /// Staff: stepping outside after installing the only usable exit.
    ExitRoom { to: TilePos },
    /// Staff: walking to a claimed job.
    GoWork { job: JobId },
    /// Staff: doing a claimed job.
    Work { job: JobId },
    /// Staff: walking to a locker, to wait for work or for a break.
    GoLocker { rest: bool },
    /// Staff: waiting for work until `until` or until the board changes.
    WaitForWork { until: u64 },
    /// Staff: a standing break, until rested.
    Break,
    /// Staff: not paid, standing about until they are.
    Strike,
    /// Staff: let go, walking off the site.
    Leave,
    /// Room staff: walking to `post` in `room`.
    GoPost {
        room: RoomId,
        #[serde(with = "protocol::entity_serde")]
        post: Entity,
        station: Station,
    },
    /// Room staff: at `post`, serving or cooking. `quiet` is the last tick
    /// there was anything to do.
    Serve {
        room: RoomId,
        #[serde(with = "protocol::entity_serde")]
        post: Entity,
        station: Station,
        quiet: u64,
    },
}

impl Task {
    /// The object the task uses, if any.
    pub fn object(&self) -> Option<Entity> {
        match *self {
            Task::GoShop { object, .. }
            | Task::Queue { object, .. }
            | Task::Buy { object, .. }
            | Task::GoRest { object, .. }
            | Task::Rest { object, .. } => Some(object),
            Task::Visit { stage, .. } => stage
                .used()
                .or(stage.seat().map(|(object, _)| object))
                .or(stage.line()),
            Task::GoPost { post, .. } | Task::Serve { post, .. } => Some(post),
            _ => None,
        }
    }

    /// The seat the task holds: walking to it or sitting on it.
    pub fn seat(&self) -> Option<(Entity, usize)> {
        match *self {
            Task::GoRest { object, seat } | Task::Rest { object, seat, .. } => Some((object, seat)),
            Task::Visit { stage, .. } => stage.seat(),
            _ => None,
        }
    }

    /// The line the task stands in, by the object (or room) it is for.
    pub fn line(&self) -> Option<Entity> {
        match *self {
            Task::GoShop { object, .. } | Task::Queue { object, .. } | Task::Buy { object, .. } => {
                Some(object)
            }
            Task::Visit { stage, .. } => stage.line(),
            _ => None,
        }
    }

    /// The single-use object the task holds: a toilet, sink, arcade cabinet
    /// or shelf being browsed.
    pub fn used(&self) -> Option<Entity> {
        match *self {
            Task::Visit { stage, .. } => stage.used(),
            _ => None,
        }
    }

    /// The staff post the task holds.
    pub fn post(&self) -> Option<Entity> {
        match *self {
            Task::GoPost { post, .. } | Task::Serve { post, .. } => Some(post),
            _ => None,
        }
    }

    /// The job the task is about, if any.
    pub fn job(&self) -> Option<JobId> {
        match *self {
            Task::GoWork { job } | Task::Work { job } => Some(job),
            _ => None,
        }
    }

    /// The need a visitor is seeing to, if any.
    pub fn need(&self) -> Option<Need> {
        match *self {
            Task::GoShop { need, .. }
            | Task::Queue { need, .. }
            | Task::Buy { need, .. }
            | Task::Visit { need, .. } => Some(need),
            Task::GoRest { .. } | Task::Rest { .. } => Some(Need::Rest),
            _ => None,
        }
    }

    fn activity(&self, moving: bool) -> Activity {
        match self {
            Task::Queue { .. } => Activity::Queuing,
            Task::Buy { .. } => Activity::Buying,
            Task::Rest { .. } | Task::Break => Activity::Resting,
            Task::Board { .. } => Activity::Boarding,
            Task::Work { .. }
            | Task::Serve {
                station: Station::Bench,
                ..
            } => Activity::Working,
            Task::Serve { .. } => Activity::Serving,
            Task::Visit { stage, .. } => stage.activity(moving),
            _ if moving => Activity::Walking,
            _ => Activity::Idle,
        }
    }
}

/// A peon's mind. Server only.
#[derive(Component, Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Brain {
    /// The peon's place in the order everyone came ashore or was hired,
    /// from [`PeonSerials`]. Peons think in this order each tick, and their
    /// needs grow on ticks staggered by it, rather than by entity, whose id
    /// depends on everything else spawned before; so runs repeat. 0 for
    /// peons made by hand, which then go by entity.
    pub serial: u64,
    pub task: Task,
    /// Tick the current task began.
    pub task_started: u64,
    /// Where the peon returns to when done: for visitors, the ship's ramp;
    /// for staff, where they wait for work.
    pub home: Pose,
    /// Pays up to `fair_price` times this. See `economy::price_tolerance`.
    pub tolerance: f64,
    /// Walking speed in metres per second.
    pub speed: f32,
    /// Tries made at each need, indexed like [`Need::ALL`].
    pub attempts: [u8; Need::COUNT],
    /// Objects and rooms (by entity) already tried and found wanting.
    #[serde(with = "protocol::save::entity_seq")]
    pub tried: Vec<Entity>,
    /// Tick `attempts` and `tried` were last cleared, for passengers.
    pub memory_since: u64,
    /// Whether the peon has had its rest or stroll.
    pub had_leisure: bool,
    /// Called home: go back now, a little faster.
    pub recalled: bool,
    /// Times disgusted by filth or pests; each lowers what they will pay.
    pub disgust: u8,
    /// Tick of the last disgust, for the cooldown.
    pub disgusted_at: Option<u64>,
    /// Slipped: standing still until this tick.
    pub stumble_until: u64,
    /// The tile the peon was last seen on, to notice stepping onto a new one.
    pub last_tile: Option<TilePos>,
    /// Visitors: how fast each need grows, in points per tick.
    pub growth: [f32; Need::COUNT],
    /// Fractions of a point of growth not yet added.
    pub carry: [f32; Need::COUNT],
    /// Visitors: how the visit is going.
    pub mood: Mood,
    /// Passengers: the tick to start back for the ship.
    pub leave_at: Option<u64>,
    /// Passengers: the group they came ashore with.
    pub group: Option<u32>,
    /// Passengers: strolls in a row with nothing they wanted.
    pub idle_rounds: u8,
    /// When they joined the line they are in, to see how long service took.
    pub queued_at: Option<u64>,
    /// The shelf a shopper has just looked over, to buy from first.
    #[serde(with = "protocol::save::entity_opt")]
    pub browsed: Option<Entity>,
    /// Crew on a refuelling stop: no time for a sit-down meal, a browse or
    /// a lounge, only a quick drink or snack.
    pub quick: bool,
}

impl Brain {
    /// A fresh mind with `task`, for a peon of the given speed and price
    /// tolerance whose home is `home`.
    pub fn new(task: Task, now: u64, home: Pose, tolerance: f64, speed: f32) -> Self {
        Self {
            serial: 0,
            task,
            task_started: now,
            home,
            tolerance,
            speed,
            attempts: [0; Need::COUNT],
            tried: Vec::new(),
            memory_since: now,
            had_leisure: false,
            recalled: false,
            disgust: 0,
            disgusted_at: None,
            stumble_until: 0,
            last_tile: None,
            growth: [0.0; Need::COUNT],
            carry: [0.0; Need::COUNT],
            mood: Mood::default(),
            leave_at: None,
            group: None,
            idle_rounds: 0,
            queued_at: None,
            browsed: None,
            quick: false,
        }
    }

    pub fn set_task(&mut self, task: Task, now: u64) {
        self.task = task;
        self.task_started = now;
    }

    fn attempts(&mut self, need: Need) -> &mut u8 {
        &mut self.attempts[need.index()]
    }

    fn walk_speed(&self) -> f32 {
        if self.recalled {
            self.speed * tuning::HURRY_FACTOR
        } else {
            self.speed
        }
    }

    /// No time for a sit-down meal: crew on a refuelling stop, or anyone
    /// due to start back for the ship within [`tuning::MEAL_TIME_TICKS`].
    pub fn hurried(&self, now: u64) -> bool {
        self.quick
            || self
                .leave_at
                .is_some_and(|at| at <= now + tuning::MEAL_TIME_TICKS)
    }

    /// How long they wait in a line before giving up: passengers on a
    /// layover have time to kill.
    pub fn patience(&self) -> u64 {
        if self.leave_at.is_some() {
            tuning::PASSENGER_QUEUE_PATIENCE_TICKS
        } else {
            tuning::QUEUE_PATIENCE_TICKS
        }
    }

    /// The price tolerance after disgust.
    pub fn effective_tolerance(&self) -> f64 {
        senses::disgusted_tolerance(self.tolerance, self.disgust)
    }
}

/// The kind of good a loose object sells for a need, if it is bought.
pub fn good_kind_for(need: Need) -> Option<GoodKind> {
    customers::loose_kind(need)
}

/// Where a peon is walking to.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WalkGoal {
    /// The walkable tile the route ends on.
    pub tile: TilePos,
    /// The exact spot to stop on, and the facing to take there.
    pub spot: Pose,
    /// Keep the spot's height on arrival (a seat) instead of the floor's.
    pub keep_height: bool,
    /// Walk in a straight line, ignoring the grid. The last resort.
    pub straight: bool,
}

/// A planned route: the points to walk through and the tile path they
/// follow.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Route {
    /// Points to walk through, nearest first. `y` is the floor height of the
    /// point's level, so a change of `y` between points is a step between
    /// levels.
    pub points: VecDeque<Vec3>,
    /// For each point, its index in `path`; `None` for a final spot off the
    /// path's last tile centre.
    pub marks: VecDeque<Option<usize>>,
    /// The tile path the points follow.
    pub path: Vec<TilePos>,
}

/// A peon's route. Server only.
#[derive(Component, Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Walker {
    /// Points still to walk through, nearest first. `y` is the floor height
    /// of the point's level.
    pub route: VecDeque<Vec3>,
    /// Index in `path` of each point of `route`.
    pub marks: VecDeque<Option<usize>>,
    /// The tile path the route follows.
    pub path: Vec<TilePos>,
    /// Index in `path` of the last route point passed.
    pub reached: usize,
    /// Where the straight stretch now being walked began.
    pub from: Vec3,
    pub goal: Option<WalkGoal>,
    /// [`NavGrid::revision`] the route was last found good on.
    pub revision: u64,
    /// The map changed and the route no longer works: waiting for a turn to
    /// plan a new one.
    pub broken: bool,
}

impl Walker {
    /// A walker following `route` from `at` to `goal`.
    pub fn following(route: Route, at: Vec3, goal: WalkGoal, revision: u64) -> Self {
        Self {
            route: route.points,
            marks: route.marks,
            path: route.path,
            reached: 0,
            from: at,
            goal: Some(goal),
            revision,
            broken: false,
        }
    }

    /// Stops walking.
    pub fn stop(&mut self) {
        self.goal = None;
        self.route.clear();
        self.marks.clear();
        self.path.clear();
        self.broken = false;
    }

    /// The tiles of the path still ahead, from the last point passed.
    pub fn remaining_path(&self) -> &[TilePos] {
        &self.path[self.reached.min(self.path.len())..]
    }

    /// Whether the rest of the route can still be walked on `nav`: every
    /// step of the remaining tile path is legal and every straight stretch
    /// between remaining points on one level is still clear.
    pub fn still_walkable(&self, nav: &NavGrid) -> bool {
        let rest = self.remaining_path();
        if rest.is_empty() {
            return true;
        }
        if nav
            .path_cost(&NavPath {
                tiles: rest.to_vec(),
            })
            .is_none()
        {
            return false;
        }
        let mut previous = self.path.get(self.reached).copied();
        for mark in self.marks.iter().flatten() {
            let Some(&tile) = self.path.get(*mark) else {
                continue;
            };
            if let Some(from) = previous
                && from.level == tile.level
                && !nav.clear_line(from, tile)
            {
                return false;
            }
            previous = Some(tile);
        }
        true
    }
}

/// Who is using or waiting for each object, who sits on each seat, and who
/// works each staff post. Server only. A claim stands only while the
/// claimant's task names it; [`prune_claims`] drops the rest every tick.
#[derive(Resource, Default, Debug)]
pub struct Claims {
    /// Peons in line for each object (or a room's line, by the room's
    /// entity); the first one is using it.
    pub queues: HashMap<Entity, Vec<Entity>>,
    /// Who sits on each `(object, seat)`.
    pub seats: HashMap<(Entity, usize), Entity>,
    /// Who is using each single-use object: a toilet, sink, arcade cabinet,
    /// a shelf being browsed.
    pub uses: HashMap<Entity, Entity>,
    /// Which staff member works each post: a counter's or cooker's `staff`
    /// socket.
    pub posts: HashMap<Entity, Entity>,
}

impl Claims {
    /// Joins the line for `object` if not in it. Returns whether `peon` is
    /// at the front.
    pub fn join(&mut self, object: Entity, peon: Entity) -> bool {
        let line = self.queues.entry(object).or_default();
        if !line.contains(&peon) {
            line.push(peon);
        }
        line.first() == Some(&peon)
    }

    pub fn is_first(&self, object: Entity, peon: Entity) -> bool {
        self.queues
            .get(&object)
            .is_some_and(|line| line.first() == Some(&peon))
    }

    /// Where `peon` stands in the line for `object`: 0 is at the front.
    pub fn place(&self, object: Entity, peon: Entity) -> Option<usize> {
        self.queues
            .get(&object)
            .and_then(|line| line.iter().position(|&p| p == peon))
    }

    /// How many are in line for `object`, the one being served included.
    pub fn line_len(&self, object: Entity) -> usize {
        self.queues.get(&object).map_or(0, Vec::len)
    }

    pub fn leave(&mut self, object: Entity, peon: Entity) {
        if let Some(line) = self.queues.get_mut(&object) {
            line.retain(|&p| p != peon);
            if line.is_empty() {
                self.queues.remove(&object);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Observers

fn is_server_role(role: &Option<Res<Role>>) -> bool {
    role.as_ref().is_some_and(|role| **role == Role::Server)
}

/// A name drawn from the species' list, sometimes with a title.
pub fn peon_name(rng: &mut fastrand::Rng, species: Option<&SpeciesDef>) -> String {
    let names: Vec<&str> = species
        .map(|s| s.names.iter().map(String::as_str).collect())
        .filter(|names: &Vec<&str>| !names.is_empty())
        .unwrap_or_else(|| tuning::FALLBACK_NAMES.to_vec());
    let mut name = rng
        .choice(names.iter())
        .copied()
        .unwrap_or("Nobody")
        .to_owned();
    if rng.u32(0..tuning::EPITHET_ONE_IN.max(1)) == 0
        && let Some(epithet) = rng.choice(tuning::EPITHETS.iter())
    {
        name = format!("{name} {epithet}");
    }
    name
}

/// Spawns one visitor of `ship` at `ramp` with needs drawn for its kind.
fn spawn_visitor(
    role: PeonRole,
    ramp: Pose,
    now: u64,
    pause: u64,
    data: &GameData,
    rng: &mut fastrand::Rng,
    serial: u64,
    commands: &mut Commands,
) -> (Entity, Brain) {
    let visitor = match role {
        PeonRole::Passenger { .. } => Visitor::Passenger,
        _ => Visitor::Crew,
    };
    let species = rng.choice(data.species.iter());
    let (species_id, speed, thirst, hunger, growth) = species.map_or(
        (
            "unknown".to_owned(),
            1.2,
            50,
            50,
            protocol::peons::NeedGrowth::default(),
        ),
        |s| (s.id.clone(), s.walk_speed, s.thirst, s.hunger, s.growth),
    );
    let name = peon_name(rng, species);
    let needs = needs::arrival_needs(rng, thirst, hunger, visitor);
    let tolerance = economy::price_tolerance(rng);
    let thought = strongest_need(&needs).and_then(needs::need_thought);
    let mut brain = Brain::new(
        Task::Loiter {
            until: now + tuning::ARRIVAL_PAUSE_TICKS + pause,
        },
        now,
        ramp,
        tolerance,
        speed,
    );
    brain.growth = needs::growth_per_tick(&growth, visitor);
    brain.serial = serial;
    let entity = commands
        .spawn((
            Peon {
                species: species_id,
                name,
                role,
            },
            PeonMotion {
                pos: ramp.pos,
                heading: ramp.yaw,
                moving: false,
                speed,
            },
            PeonStatus {
                activity: Activity::Idle,
                needs,
                thought,
                thought_started: now,
                satisfaction: brain.mood.published(),
            },
            Walker::default(),
            Replicated,
        ))
        .id();
    (entity, brain)
}

fn spawn_crew(
    spawn: On<SpawnCrew>,
    role: Option<Res<Role>>,
    data: Res<GameData>,
    clock: Option<Res<GameClock>>,
    ships: Query<&protocol::ships::Ship>,
    mut rng: ResMut<PeonRng>,
    mut serials: ResMut<PeonSerials>,
    mut commands: Commands,
) {
    if !is_server_role(&role) {
        return;
    }
    let now = clock.map_or(0, |clock| clock.tick);
    // Crew of a ship on a refuelling stop (no layover) are only in for a
    // quick drink or snack. Crew of one with a layover start back before it
    // ends, as its passengers do.
    let ship = ships.get(spawn.ship).ok();
    let def = ship.and_then(|ship| data.ship(&ship.def));
    let quick = def.is_some_and(|def| def.layover_minutes == 0);
    let leave_at = ship.zip(def).filter(|_| !quick).map(|(ship, def)| {
        (ship.phase_started + def.layover_ticks()).saturating_sub(tuning::CREW_RETURN_TICKS)
    });
    let (entity, mut brain) = spawn_visitor(
        PeonRole::Crew { ship: spawn.ship },
        spawn.ramp,
        now,
        0,
        &data,
        &mut rng.0,
        serials.take_next(),
        &mut commands,
    );
    brain.quick = quick;
    brain.leave_at = leave_at;
    commands.entity(entity).insert(brain);
}

fn spawn_passengers(
    spawn: On<SpawnPassengers>,
    role: Option<Res<Role>>,
    data: Res<GameData>,
    clock: Option<Res<GameClock>>,
    mut rng: ResMut<PeonRng>,
    mut serials: ResMut<PeonSerials>,
    mut life: ResMut<RoomLife>,
    mut commands: Commands,
) {
    if !is_server_role(&role) {
        return;
    }
    let now = clock.map_or(0, |clock| clock.tick);
    let group = (spawn.count > 1).then(|| life.new_group());
    for i in 0..spawn.count {
        let (entity, mut brain) = spawn_visitor(
            PeonRole::Passenger { ship: spawn.ship },
            spawn.ramp,
            now,
            i as u64 * tuning::PASSENGER_STEP_OFF_TICKS,
            &data,
            &mut rng.0,
            serials.take_next(),
            &mut commands,
        );
        brain.leave_at = Some(spawn.until);
        brain.group = group;
        // Passengers have time to kill: no single stroll then home.
        brain.had_leisure = true;
        commands.entity(entity).insert(brain);
    }
}

/// The ship a visitor came on.
fn ship_of(peon: &Peon) -> Option<Entity> {
    peon.role.ship()
}

#[cfg(test)]
fn crew_of(peon: &Peon) -> Option<Entity> {
    match peon.role {
        PeonRole::Crew { ship } => Some(ship),
        PeonRole::Staff { .. } | PeonRole::Passenger { .. } => None,
    }
}

/// Release posts and queues at the old location. A diner with a meal can
/// finish it standing up when the table is carried away.
fn leave_moved_equipment(
    moved: On<build::EquipmentMoved>,
    clock: Res<GameClock>,
    mut peons: Query<(&mut Brain, &mut Walker, &mut PeonMotion)>,
) {
    use visit::{SeatFor, Stage};
    for (mut brain, mut walker, mut motion) in &mut peons {
        if brain.task.object() != Some(moved.0) {
            continue;
        }
        let next = match brain.task {
            Task::Visit {
                room,
                need,
                stage:
                    Stage::Seat {
                        meal: SeatFor::Meal(order),
                        since,
                        until,
                        ..
                    },
            } => Task::Visit {
                room,
                need,
                stage: Stage::Stand {
                    order,
                    since,
                    until,
                },
            },
            Task::Visit {
                room,
                need,
                stage:
                    Stage::ToSeat {
                        meal: SeatFor::Meal(order),
                        ..
                    },
            } => Task::Visit {
                room,
                need,
                stage: Stage::Stand {
                    order,
                    since: clock.tick,
                    until: None,
                },
            },
            _ => Task::Think,
        };
        walker.stop();
        motion.moving = false;
        brain.set_task(next, clock.tick);
    }
}

fn recall_crew(recall: On<RecallCrew>, mut peons: Query<(&Peon, &mut Brain)>) {
    for (peon, mut brain) in &mut peons {
        if ship_of(peon) == Some(recall.ship) && !brain.recalled {
            brain.recalled = true;
            if !matches!(brain.task, Task::GoHome | Task::Board { .. }) {
                let started = brain.task_started;
                brain.set_task(Task::Think, started);
            }
        }
    }
}

fn remove_left_behind(
    leaving: On<ShipLeaving>,
    peons: Query<(Entity, &Peon)>,
    mut commands: Commands,
) {
    for (entity, peon) in &peons {
        if ship_of(peon) == Some(leaving.ship) {
            commands.entity(entity).despawn();
        }
    }
}

// ---------------------------------------------------------------------------
// Tick

/// Drops claims by peons that are gone or have moved on, and meals ordered
/// by customers who no longer wait for them: recalled to their ship, the
/// room closed, tired of waiting. Such a customer gets their money back. A
/// meal not yet started goes back on the cooker's stock; one the cook had
/// started is wasted, and booked as spoilage.
fn prune_claims(
    mut claims: ResMut<Claims>,
    mut life: ResMut<RoomLife>,
    brains: Query<&Brain>,
    mut till: Till,
    mut stocks: Query<&mut Stock>,
) {
    let task = |peon: Entity| brains.get(peon).ok().map(|brain| brain.task);
    claims.queues.retain(|&object, line| {
        line.retain(|&peon| task(peon).is_some_and(|t| t.line() == Some(object)));
        !line.is_empty()
    });
    claims
        .seats
        .retain(|&seat, &mut peon| task(peon).is_some_and(|t| t.seat() == Some(seat)));
    claims
        .uses
        .retain(|&object, &mut peon| task(peon).is_some_and(|t| t.used() == Some(object)));
    claims
        .posts
        .retain(|&post, &mut peon| task(peon).is_some_and(|t| t.post() == Some(post)));
    let dropped = life.prune_orders(|customer, room, id| {
        task(customer).is_some_and(|t| life::waits_for_order(&t, room, id))
    });
    for (room, order) in dropped {
        let Some(paid) = order.paid else {
            continue;
        };
        let restock = !order.started();
        let Some(good) = till.data.goods.get(paid.good).map(|good| good.id.clone()) else {
            continue;
        };
        let mut stock = stocks.get_mut(paid.source).ok();
        let slot = stock
            .as_mut()
            .and_then(|stock| stock.slots.get_mut(paid.slot))
            .filter(|slot| slot.good == good);
        till.refund(slot, &good, paid.source, paid.sale, restock, Some(room));
        if !restock {
            life.stats.meals_wasted += 1;
        }
    }
}

/// A pest nest a peon can notice, for [`Surroundings::nests`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NestSpot {
    pub tile: TilePos,
    pub population: u16,
}

/// Everything a peon looks at while thinking and walking.
pub struct Surroundings<'a> {
    pub now: u64,
    pub nav: &'a NavGrid,
    pub lanes: Option<&'a protocol::peons::QueueLanes>,
    crowd: crowd::Crowd,
    pub index: &'a ObjectIndex,
    pub metas: &'a ModelMetas,
    pub data: &'a GameData,
    pub site: Option<&'a Site>,
    /// Grime and litter, if the fields are running.
    pub fields: Option<&'a Fields>,
    /// Live pest nests.
    pub nests: &'a [NestSpot],
    /// Objects that are out of order.
    pub broken: &'a HashSet<Entity>,
    /// Route replans still allowed this tick.
    pub replans: Cell<u32>,
    /// The port's rooms, if the rooms crate is running.
    pub rooms: Option<&'a Rooms>,
    /// Research modifiers, if research is running. Missing reads as neutral.
    pub modifiers: Option<&'a Modifiers>,
}

impl<'a> Surroundings<'a> {
    /// The surroundings with no site, fields, nests, broken objects, rooms
    /// or research.
    pub fn new(
        now: u64,
        nav: &'a NavGrid,
        index: &'a ObjectIndex,
        metas: &'a ModelMetas,
        data: &'a GameData,
        broken: &'a HashSet<Entity>,
    ) -> Self {
        Self {
            now,
            nav,
            lanes: None,
            crowd: Default::default(),
            index,
            metas,
            data,
            site: None,
            fields: None,
            nests: &[],
            broken,
            replans: Cell::new(tuning::REPLANS_PER_TICK),
            rooms: None,
            modifiers: None,
        }
    }

    /// A research factor, 1.0 when no project touches it.
    pub fn factor(&self, factor: Factor) -> f32 {
        self.modifiers.map_or(1.0, |m| m.get(factor)).max(0.01)
    }

    /// How much faster staff walk: `Factor::StaffWalkSpeed`.
    pub fn staff_walk(&self) -> f32 {
        self.factor(Factor::StaffWalkSpeed)
    }

    /// How much faster staff work: `Factor::StaffWorkSpeed`.
    pub fn staff_work(&self) -> f32 {
        self.factor(Factor::StaffWorkSpeed)
    }

    /// The level a position is on.
    pub fn level_at(&self, pos: Vec3) -> Level {
        (pos.y / LEVEL_HEIGHT + 0.25)
            .floor()
            .clamp(0.0, Level::MAX as f32) as Level
    }

    /// The tile a position is on.
    pub fn tile_at(&self, pos: Vec3) -> TilePos {
        TilePos::from_world(pos, self.level_at(pos))
    }

    /// The walkable tile nearest a position, for planning from it. Someone
    /// standing deep inside something unwalkable (a ship that docked over
    /// them) looks as far as [`tuning::ESCAPE_RADIUS`] for a way out.
    pub fn walkable_near(&self, pos: Vec3) -> Option<TilePos> {
        let tile = self.tile_at(pos);
        self.nav
            .nearest_walkable(tile, tuning::NEAREST_WALKABLE_RADIUS)
            .or_else(|| self.nav.nearest_walkable(tile, tuning::ESCAPE_RADIUS))
    }

    /// Whether an object is out of order.
    pub fn is_broken(&self, object: Entity) -> bool {
        self.broken.contains(&object)
    }

    /// Height of the walking surface on `tile`: the floor, raised by a
    /// ground-layer object such as a landing pad to its highest socket.
    pub fn surface_y(&self, tile: TilePos) -> f32 {
        let floor = level_floor_y(tile.level);
        let raised = self
            .index
            .at(tile, ObjectLayer::Ground)
            .and_then(|entity| self.index.get(entity))
            .and_then(|object| self.metas.get(&object.def))
            .map(|meta| {
                meta.sockets
                    .values()
                    .map(|socket| socket.translation[1])
                    .fold(0.0f32, f32::max)
            })
            .unwrap_or(0.0);
        floor + raised.clamp(0.0, tuning::MAX_SURFACE_HEIGHT)
    }

    /// The walkable tile to aim for to reach `spot`.
    pub fn goal_tile(&self, spot: Vec3, level: Level) -> Option<TilePos> {
        self.nav.nearest_walkable(
            TilePos::from_world(spot, level),
            tuning::NEAREST_WALKABLE_RADIUS,
        )
    }

    /// Where a peon stands to use an object: its `use` socket, or the tile
    /// in front of it.
    pub fn use_spot(&self, object: &PlacedObject) -> Pose {
        self.metas.use_spot(object)
    }

    /// Plans a route from `from` to `spot` through `tile`.
    pub fn route(&self, from: Vec3, tile: TilePos, spot: Vec3) -> Option<Route> {
        let here = self.tile_at(from);
        let start = self.walkable_near(from)?;
        let path = self.nav.find_path(start, tile)?;
        Some(self.route_along(path, here == start, tile, spot))
    }

    /// Turns a tile path into a route ending on `spot`.
    pub fn route_along(
        &self,
        path: NavPath,
        inside_start: bool,
        tile: TilePos,
        spot: Vec3,
    ) -> Route {
        let waypoints = self.nav.waypoints(&path);
        let mut points = VecDeque::with_capacity(waypoints.len() + 1);
        let mut marks = VecDeque::with_capacity(waypoints.len() + 1);
        let mut j = 0;
        for waypoint in &waypoints {
            while j + 1 < path.tiles.len() && path.tiles[j] != *waypoint {
                j += 1;
            }
            points.push_back(waypoint.center());
            marks.push_back(Some(j));
        }
        // Already inside the first tile: head straight for the next turn,
        // unless that is a step to another level.
        if inside_start
            && points.len() >= 2
            && waypoints.first().map(|t| t.level) == waypoints.get(1).map(|t| t.level)
        {
            points.pop_front();
            marks.pop_front();
        }
        let spot_tile = TilePos::from_world(spot, tile.level);
        let spot = Vec3::new(spot.x, level_floor_y(tile.level), spot.z);
        match points.back_mut() {
            Some(last) if spot_tile == tile => *last = spot,
            _ => {
                points.push_back(spot);
                marks.push_back(None);
            }
        }
        Route {
            points,
            marks,
            path: path.tiles,
        }
    }

    /// Takes one of this tick's replans, if any are left.
    fn take_replan(&self) -> bool {
        let left = self.replans.get();
        if left == 0 {
            return false;
        }
        self.replans.set(left - 1);
        true
    }
}

/// Starts walking to `spot`, aiming for the walkable tile nearest it.
/// Returns false if there is no route.
pub fn start_walk(
    walker: &mut Walker,
    at: Vec3,
    spot: Pose,
    keep_height: bool,
    world: &Surroundings,
) -> bool {
    let level = world.level_at(spot.pos);
    let Some(tile) = world.goal_tile(spot.pos, level) else {
        return false;
    };
    let Some(route) = world.route(at, tile, spot.pos) else {
        return false;
    };
    *walker = Walker::following(
        route,
        at,
        WalkGoal {
            tile,
            spot,
            keep_height,
            straight: false,
        },
        world.nav.revision(),
    );
    true
}

/// Walks straight to `spot`, through anything. The last resort.
fn start_straight_walk(walker: &mut Walker, at: Vec3, spot: Pose, world: &Surroundings) {
    let level = world.level_at(spot.pos);
    let mut point = spot.pos;
    point.y = level_floor_y(level);
    *walker = Walker {
        route: VecDeque::from([point]),
        marks: VecDeque::from([None]),
        path: Vec::new(),
        reached: 0,
        from: at,
        goal: Some(WalkGoal {
            tile: TilePos::from_world(spot.pos, level),
            spot,
            keep_height: false,
            straight: true,
        }),
        revision: world.nav.revision(),
        broken: false,
    };
}

/// How a step of walking went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Walking,
    Arrived,
    /// The route is gone and no new one can be found.
    NoRoute,
}

/// Height along a step between levels at `pos`: flat for the first and
/// last half tile, climbing evenly in between. Used when `nav` has no link
/// to ask; stairs answer through `nav::LinkStep::height_at`, which follows
/// the same profile.
pub fn stair_height(from: Vec3, to: Vec3, pos: Vec3) -> f32 {
    let length = Vec2::new(to.x - from.x, to.z - from.z).length();
    let along = Vec2::new(pos.x - from.x, pos.z - from.z)
        .length()
        .min(length);
    let t = if length <= 1.0 {
        if length <= 1e-4 { 1.0 } else { along / length }
    } else {
        ((along - 0.5) / (length - 1.0)).clamp(0.0, 1.0)
    };
    from.y + (to.y - from.y) * t
}

fn level_of_y(y: f32) -> Level {
    (y / LEVEL_HEIGHT).round().clamp(0.0, Level::MAX as f32) as Level
}

/// Moves a peon one tick along its route at `speed` metres per second.
///
/// When the map has changed it checks the rest of the route and replans
/// only if it no longer works, as this tick's replan budget allows.
pub fn walk(
    walker: &mut Walker,
    motion: &mut PeonMotion,
    speed: f32,
    world: &Surroundings,
) -> Step {
    let Some(goal) = walker.goal else {
        motion.moving = false;
        return Step::Arrived;
    };
    let revision = world.nav.revision();
    if !goal.straight && walker.revision != revision && !walker.broken {
        if walker.still_walkable(world.nav) {
            walker.revision = revision;
        } else {
            walker.broken = true;
        }
    }
    if walker.broken {
        if !world.nav.is_walkable(goal.tile) {
            walker.stop();
            motion.moving = false;
            return Step::NoRoute;
        }
        if !world.take_replan() {
            // Wait a tick for a turn to plan.
            motion.moving = false;
            return Step::Walking;
        }
        match world.route(motion.pos, goal.tile, goal.spot.pos) {
            Some(route) => *walker = Walker::following(route, motion.pos, goal, revision),
            None => {
                walker.stop();
                motion.moving = false;
                return Step::NoRoute;
            }
        }
    }
    let mut budget = speed / TICKS_PER_SECOND as f32;
    while budget > 0.0 {
        let Some(&target) = walker.route.front() else {
            break;
        };
        let delta = Vec3::new(target.x - motion.pos.x, 0.0, target.z - motion.pos.z);
        let distance = delta.length();
        if distance > 1e-4 {
            motion.heading = yaw_towards(delta);
        }
        if distance <= budget {
            motion.pos.x = target.x;
            motion.pos.z = target.z;
            budget -= distance;
            walker.from = target;
            walker.route.pop_front();
            if let Some(Some(mark)) = walker.marks.pop_front() {
                walker.reached = mark;
            }
        } else {
            let direction = delta / distance;
            motion.pos = if !goal.straight && level_of_y(target.y) == level_of_y(walker.from.y) {
                world.crowd.advance(motion.pos, direction, budget, target, world.nav)
            } else {
                motion.pos + direction * budget
            };
            budget = 0.0;
        }
    }
    motion.pos.y = match walker.route.front() {
        Some(&target) if level_of_y(target.y) != level_of_y(walker.from.y) => {
            let from = TilePos::from_world(walker.from, level_of_y(walker.from.y));
            let to = TilePos::from_world(target, level_of_y(target.y));
            match world.nav.link_step(from, to) {
                Some(step) => step.height_at(motion.pos),
                None => stair_height(walker.from, target, motion.pos),
            }
        }
        Some(&target) => world.surface_y(TilePos::from_world(motion.pos, level_of_y(target.y))),
        None => world.surface_y(TilePos::from_world(motion.pos, level_of_y(walker.from.y))),
    };
    if walker.route.is_empty() {
        motion.pos = if goal.keep_height {
            goal.spot.pos
        } else {
            Vec3::new(goal.spot.pos.x, motion.pos.y, goal.spot.pos.z)
        };
        motion.heading = goal.spot.yaw;
        motion.moving = false;
        walker.stop();
        return Step::Arrived;
    }
    motion.moving = true;
    motion.speed = speed;
    Step::Walking
}

/// Moves straight towards `spot` on the floor, for short shuffles such as
/// moving up a queue. Returns whether it is there.
pub fn shuffle_towards(motion: &mut PeonMotion, spot: Pose, speed: f32) -> bool {
    let delta = Vec3::new(spot.pos.x - motion.pos.x, 0.0, spot.pos.z - motion.pos.z);
    let distance = delta.length();
    let budget = speed / TICKS_PER_SECOND as f32;
    if distance <= budget.max(1e-3) {
        motion.pos.x = spot.pos.x;
        motion.pos.z = spot.pos.z;
        motion.heading = spot.yaw;
        motion.moving = false;
        return true;
    }
    motion.heading = yaw_towards(delta);
    motion.pos += delta / distance * budget;
    motion.moving = true;
    motion.speed = speed;
    false
}

/// The most pressing need at or above the threshold.
pub fn strongest_need(needs: &Needs) -> Option<Need> {
    needs::pressing(needs).first().copied()
}

pub(crate) fn set_thought(status: &mut PeonStatus, thought: Thought, now: u64) {
    status.thought = Some(thought);
    status.thought_started = now;
}

/// What looking for a shop found.
#[derive(Clone, Debug, PartialEq)]
pub enum ShopSearch {
    /// The nearest reachable object with the goods on the shelf.
    Found {
        object: Entity,
        socket: Pose,
        route: Route,
        tile: TilePos,
    },
    /// Objects sell it, but none reachable has any left.
    SoldOut,
    /// Objects sell it, but every reachable one is out of order.
    OutOfOrder,
    /// The reachable shops with stock have no waiting place.
    LineFull,
    /// Every object that sells it has been tried already.
    AllTried,
    /// Nothing that sells it can be reached.
    Unreachable,
}

/// Finds the nearest object, by walking distance, that has goods of `kind`
/// in stock and is not out of order, skipping `exclude`. Objects in a room
/// that sells to customers through its own counter, and objects in
/// staff-only rooms, are not loose and are skipped too.
pub fn find_shop(
    world: &Surroundings,
    stocks: &Query<&mut Stock>,
    from: Vec3,
    kind: GoodKind,
    exclude: &[Entity],
) -> ShopSearch {
    find_shop_with_lines(world, stocks, from, kind, exclude, None)
}

pub(crate) fn find_shop_with_lines(
    world: &Surroundings, stocks: &Query<&mut Stock>, from: Vec3, kind: GoodKind,
    exclude: &[Entity], claims: Option<&Claims>,
) -> ShopSearch {
    let level = world.level_at(from);
    let Some(start) = world.walkable_near(from) else {
        return ShopSearch::Unreachable;
    };
    let mut full_reachable = false;
    let mut sold_out_reachable = false;
    let mut broken_reachable = false;
    let mut tried = false;
    let mut candidates = Vec::new();
    // The index is a hash map: go by where objects stand, so runs repeat.
    for (entity, object) in world.index.iter_sorted() {
        let Ok(stock) = stocks.get(entity) else {
            continue;
        };
        if !sells_kind(stock, world.data, kind) {
            continue;
        }
        let need = match kind {
            GoodKind::Drink => Some(RoomNeed::Thirst),
            GoodKind::Food | GoodKind::Meal => Some(RoomNeed::Hunger),
            GoodKind::Retail => Some(RoomNeed::Shopping),
            _ => None,
        };
        if need.is_some_and(|need| customers::in_serving_room(world, entity, need)) {
            continue;
        }
        if exclude.contains(&entity) {
            tried = true;
            continue;
        }
        let socket = world.use_spot(object);
        let Some(tile) = world.goal_tile(socket.pos, object.origin.level) else {
            continue;
        };
        if world.is_broken(entity) {
            broken_reachable |= world.nav.reachable(start, tile);
        } else if has_kind_in_stock(stock, world.data, kind) {
            let head = TilePos::from_world(socket.pos, object.origin.level);
            if claims.is_some_and(|claims| queue::painted_path(world, head)
                .is_some_and(|lane| claims.line_len(entity) >= lane.len())) {
                full_reachable |= world.nav.reachable(start, tile);
                continue;
            }
            candidates.push((entity, socket, tile));
        } else if world.nav.reachable(start, tile) {
            sold_out_reachable = true;
        }
    }
    let goals: Vec<TilePos> = candidates.iter().map(|(_, _, tile)| *tile).collect();
    match world.nav.find_path_to_any(start, &goals) {
        Some((i, path)) => {
            let mut selected = i;
            let mut path = path;
            if let Some(claims) = claims.filter(|c| c.line_len(candidates[i].0) > 0) {
                let mut best = path.tiles.len() as f32 + claims.line_len(candidates[i].0) as f32 * tuning::LOOSE_LINE_METRES;
                for (j, &(other, spot, end)) in candidates.iter().enumerate() {
                    let wait = claims.line_len(other) as f32 * tuning::LOOSE_LINE_METRES;
                    if j == i || from.distance(spot.pos) + wait >= best { continue; }
                    if let Some(route) = world.nav.find_path(start, end) {
                        let cost = route.tiles.len() as f32 + wait;
                        if cost < best {
                            best = cost;
                            selected = j;
                            path = route;
                        }
                    }
                }
            }
            let (object, socket, tile) = candidates[selected];
            let here = TilePos::from_world(from, level);
            let route = world.route_along(path, here == start, tile, socket.pos);
            ShopSearch::Found {
                object,
                socket,
                route,
                tile,
            }
        }
        None if full_reachable => ShopSearch::LineFull,
        None if sold_out_reachable => ShopSearch::SoldOut,
        None if broken_reachable => ShopSearch::OutOfOrder,
        None if tried => ShopSearch::AllTried,
        None => ShopSearch::Unreachable,
    }
}

/// A free seat to rest on: the nearest reachable one, as `(object, seat
/// index, pose)`, among objects of kind `seat` (benches). Seats are a seat
/// object's `seat_*` sockets, or its `use` socket if it has none. A
/// `customer` skips seats in staff-only rooms and in rooms that seat
/// visitors through their own visit (a lounge's bench is used through the
/// lounge).
pub fn find_seat(
    world: &Surroundings,
    claims: &Claims,
    from: Vec3,
    customer: bool,
) -> Option<(Entity, usize, Pose)> {
    let level = world.level_at(from);
    let start = world.walkable_near(from)?;
    let mut best: Option<(f32, ObjectKey, usize, Entity, Pose)> = None;
    for (entity, object) in world.index.iter() {
        if object.origin.level != level
            || world.data.object(&object.def).map(|d| d.kind) != Some(ObjectKind::Seat)
            || world.is_broken(entity)
        {
            continue;
        }
        if customer && customers::in_serving_room(world, entity, RoomNeed::Rest) {
            continue;
        }
        let mut seats: Vec<Pose> = world
            .metas
            .object_sockets(object, "seat")
            .into_iter()
            .map(|(_, pose)| pose)
            .collect();
        if seats.is_empty() {
            seats.push(world.use_spot(object));
        }
        for (index, pose) in seats.into_iter().enumerate() {
            if claims.seats.contains_key(&(entity, index)) {
                continue;
            }
            let Some(tile) = world.goal_tile(pose.pos, level) else {
                continue;
            };
            if !world.nav.reachable(start, tile) {
                continue;
            }
            let distance = pose.pos.distance(from);
            let key = ObjectKey::of(object);
            let better = best
                .as_ref()
                .is_none_or(|(d, k, i, ..)| (distance, key, index) < (*d, *k, *i));
            if better {
                best = Some((distance, key, index, entity, pose));
            }
        }
    }
    best.map(|(_, _, index, entity, pose)| (entity, index, pose))
}

/// The pose of seat `seat` of `object`.
fn seat_pose(world: &Surroundings, object: Entity, seat: usize) -> Option<Pose> {
    let placed = world.index.get(object)?;
    let seats = world.metas.object_sockets(placed, "seat");
    if seats.is_empty() {
        return (seat == 0).then(|| world.use_spot(placed));
    }
    seats.get(seat).map(|(_, pose)| *pose)
}

/// A random reachable spot near `from` to stroll to.
pub(crate) fn wander_spot(
    world: &Surroundings,
    rng: &mut fastrand::Rng,
    from: Vec3,
) -> Option<Pose> {
    let here = world.tile_at(from);
    let start = world.walkable_near(from)?;
    let r = tuning::WANDER_RADIUS;
    for _ in 0..8 {
        let tile = here.offset(rng.i32(-r..=r), rng.i32(-r..=r));
        if world.rooms.is_some_and(|rooms| rooms.iter().any(|r| r.kind() == "restroom" && r.contains(tile))) {
            continue;
        }
        if tile != start && world.nav.is_walkable(tile) && world.nav.reachable(start, tile) {
            let yaw = rng.f32() * std::f32::consts::TAU - std::f32::consts::PI;
            return Some(Pose::new(tile.center(), yaw));
        }
    }
    None
}

/// What crew do with nothing pressing: once, maybe a rest on a bench or a
/// stroll; then home to board.
pub(crate) fn crew_leisure(
    brain: &mut Brain,
    walker: &mut Walker,
    motion: &PeonMotion,
    world: &Surroundings,
    commons: &mut Commons,
) -> Task {
    if !brain.had_leisure {
        brain.had_leisure = true;
        if commons.rng.f64() < tuning::LEISURE_CHANCE {
            if let Some((object, seat, pose)) = find_seat(world, commons.claims, motion.pos, true)
                && start_walk(walker, motion.pos, pose, true, world)
            {
                return Task::GoRest { object, seat };
            }
            if let Some(spot) = wander_spot(world, commons.rng, motion.pos)
                && start_walk(walker, motion.pos, spot, false, world)
            {
                return Task::Wander;
            }
        }
    }
    go_home(walker, motion, brain.home, world)
}

pub(crate) fn go_home(
    walker: &mut Walker,
    motion: &PeonMotion,
    home: Pose,
    world: &Surroundings,
) -> Task {
    if !start_walk(walker, motion.pos, home, false, world) {
        start_straight_walk(walker, motion.pos, home, world);
    }
    Task::GoHome
}

/// Tries to buy one unit for `need` at a loose `object`. Returns the
/// thought it leaves.
fn purchase(
    buyer: Entity,
    species: &str,
    object: Entity,
    need: Need,
    at: TilePos,
    brain: &mut Brain,
    status: &mut PeonStatus,
    stocks: &mut Query<&mut Stock>,
    till: &mut Till,
    world: &Surroundings,
    rng: &mut fastrand::Rng,
) -> Thought {
    *brain.attempts(need) += 1;
    let (thought, feeling) = purchase_at(
        buyer, species, object, need, at, brain, status, stocks, till, world, rng,
    );
    brain.mood.feel(feeling);
    if thought == Thought::Satisfied {
        *brain.attempts(need) = 0;
        brain.idle_rounds = 0;
    } else {
        brain.tried.push(object);
    }
    thought
}

fn purchase_at(
    buyer: Entity,
    species: &str,
    object: Entity,
    need: Need,
    at: TilePos,
    brain: &mut Brain,
    status: &mut PeonStatus,
    stocks: &mut Query<&mut Stock>,
    till: &mut Till,
    world: &Surroundings,
    rng: &mut fastrand::Rng,
) -> (Thought, needs::Feeling) {
    use needs::Feeling;
    if world.is_broken(object) {
        return (Thought::Broken, Feeling::Broken);
    }
    let (Ok(mut stock), Some(kind)) = (stocks.get_mut(object), good_kind_for(need)) else {
        return (Thought::OutOfStock, Feeling::SoldOut);
    };
    let choice = choose_for_species(
        &stock,
        &till.data,
        kind,
        brain.effective_tolerance(),
        rng.f64(),
        species,
    );
    match choice {
        Choice::Buy(slot) => {
            let sale_at = SaleAt {
                buyer: Some(buyer),
                object,
                at,
            };
            if till.sell(&mut stock.slots[slot], 1, sale_at).is_some() {
                let level = status.needs.get(need);
                status
                    .needs
                    .set(need, level.saturating_sub(tuning::NEED_RELIEF));
                (Thought::Satisfied, Feeling::Bought)
            } else {
                (Thought::OutOfStock, Feeling::SoldOut)
            }
        }
        Choice::TooExpensive(slot) => {
            let good = stock.slots[slot].good.clone();
            till.record_refusal(&good);
            (Thought::TooExpensive, Feeling::TooExpensive)
        }
        Choice::OutOfStock | Choice::NotSold => (Thought::OutOfStock, Feeling::SoldOut),
    }
}

/// The shared, changing state peons work with during a tick.
pub struct Commons<'a> {
    pub claims: &'a mut Claims,
    pub life: &'a mut RoomLife,
    pub lines: &'a mut queue::Lines,
    pub rng: &'a mut fastrand::Rng,
    /// Objects used this tick, sent as [`ObjectUsed`] at the end of it.
    pub used: &'a mut Vec<ObjectUsed>,
}

/// The world as the peons see it this tick, read-only.
#[derive(SystemParam)]
pub struct PeonWorld<'w, 's> {
    lanes: Option<Res<'w, protocol::peons::QueueLanes>>,
    pub clock: Res<'w, GameClock>,
    pub nav: Res<'w, NavGrid>,
    pub index: Res<'w, ObjectIndex>,
    pub metas: Res<'w, ModelMetas>,
    pub data: Res<'w, GameData>,
    pub site: Option<Res<'w, Site>>,
    pub fields: Option<Res<'w, Fields>>,
    pub nests: Query<'w, 's, &'static Nest>,
    pub broken: Query<'w, 's, Entity, With<OutOfOrder>>,
    pub rooms: Option<Res<'w, Rooms>>,
    pub modifiers: Option<Res<'w, Modifiers>>,
}

/// Every peon this tick.
type PeonQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Peon,
        &'static mut Brain,
        &'static mut Walker,
        &'static mut PeonMotion,
        &'static mut PeonStatus,
        Option<&'static mut Staff>,
        Option<&'static mut Worker>,
        Option<&'static Occupying>,
    ),
>;

fn run_peons(
    view: PeonWorld,
    mut rng: ResMut<PeonRng>,
    mut claims: ResMut<Claims>,
    mut life: ResMut<RoomLife>,
    mut board: ResMut<JobBoard>,
    mut stocks: Query<&mut Stock>,
    mut till: Till,
    mut peons: PeonQuery,
    everything: Query<()>,
    mut used_writer: MessageWriter<ObjectUsed>,
    mut commands: Commands,
) {
    let ticking = std::time::Instant::now();
    let now = view.clock.tick;
    let broken: HashSet<Entity> = view.broken.iter().collect();
    let mut nests: Vec<NestSpot> = view
        .nests
        .iter()
        .filter(|nest| nest.population > 0)
        .map(|nest| NestSpot {
            tile: nest.tile,
            population: nest.population,
        })
        .collect();
    nests.sort_by_key(|nest| nest.tile);
    let world = Surroundings {
        now,
        nav: &view.nav,
        lanes: view.lanes.as_deref(),
        crowd: crowd::Crowd::from_walkers(peons.iter().map(|(_, _, brain, _, motion, ..)| (brain.serial, motion.pos))),
        index: &view.index,
        metas: &view.metas,
        data: &view.data,
        site: view.site.as_deref(),
        fields: view.fields.as_deref(),
        nests: &nests,
        broken: &broken,
        replans: Cell::new(tuning::REPLANS_PER_TICK),
        rooms: view.rooms.as_deref(),
        modifiers: view.modifiers.as_deref(),
    };
    // This tick's picture of the rooms, from what everyone is doing.
    life.begin_tick(now);
    for (entity, peon, brain, ..) in peons.iter() {
        let role = match peon.role {
            PeonRole::Staff { role } => Some(role),
            _ => None,
        };
        life.see(entity, &brain.task, role, |post| {
            visit::has_tag(&world, post, tuning::TAG_COUNTER)
        });
    }
    // Cooks in a back kitchen are on duty for the rooms it cooks for.
    if let Some(rooms) = world.rooms {
        life.share_kitchen_duty(rooms.kitchen_links());
    }
    let mut lines = queue::Lines::default();
    let mut used = Vec::new();
    let mut commons = Commons {
        claims: &mut claims,
        life: &mut life,
        lines: &mut lines,
        rng: &mut rng.0,
        used: &mut used,
    };
    let mut thinks = 0u32;
    // Everyone in the order they came, not by entity: entity ids depend on
    // everything else spawned before (replication's chunk entities, at
    // real-time intervals), so they differ between runs.
    let mut ordered: Vec<(u64, Entity)> = peons
        .iter()
        .map(|(entity, _, brain, ..)| (brain.serial, entity))
        .collect();
    ordered.sort();
    for (serial, entity) in ordered {
        world.crowd.current.set(serial);
        let Ok((
            _,
            peon,
            mut brain,
            mut walker,
            mut motion_ref,
            mut status_ref,
            staff,
            worker,
            occupying,
        )) = peons.get_mut(entity)
        else {
            continue;
        };
        let home_ship = ship_of(peon);
        if home_ship.is_some_and(|ship| !everything.contains(ship)) {
            commands.entity(entity).despawn();
            continue;
        }
        let visitor = match peon.role {
            PeonRole::Crew { .. } => Some(Visitor::Crew),
            PeonRole::Passenger { .. } => Some(Visitor::Passenger),
            PeonRole::Staff { .. } => None,
        };
        let mut staff = staff;
        let mut worker = worker;
        let mut motion = *motion_ref;
        let mut status = *status_ref;
        if status
            .thought
            .is_some_and(|_| now.saturating_sub(status.thought_started) >= tuning::THOUGHT_TICKS)
        {
            status.thought = None;
        }
        if now.saturating_sub(brain.task_started) > tuning::TASK_TIMEOUT_TICKS
            && !matches!(
                brain.task,
                Task::Board { .. }
                    | Task::Think
                    | Task::Work { .. }
                    | Task::Strike
                    | Task::Break
                    | Task::Serve { .. }
            )
        {
            match brain.task {
                Task::GoHome => {
                    // Somehow still not home: walk straight there.
                    start_straight_walk(&mut walker, motion.pos, brain.home, &world);
                    brain.set_task(Task::GoHome, now);
                }
                Task::Leave => {
                    commands.entity(entity).despawn();
                    continue;
                }
                _ => brain.set_task(Task::Think, now),
            }
        }
        // Visitors' needs grow, a few peons each tick.
        let stagger = match brain.serial {
            0 => entity.to_bits(),
            serial => serial,
        };
        if visitor.is_some() && now.wrapping_add(stagger) % tuning::NEED_GROWTH_INTERVAL == 0 {
            let rates = brain.growth;
            let except = brain.task.need();
            needs::grow(
                &mut status.needs,
                &mut brain.carry,
                &rates,
                tuning::NEED_GROWTH_INTERVAL,
                except,
            );
        }
        if now < brain.stumble_until {
            motion.moving = false;
            status.activity = Activity::Stumbling;
            motion_ref.set_if_neq(motion);
            status_ref.set_if_neq(status);
            continue;
        }
        if brain.task == Task::Think {
            if thinks >= tuning::THINKS_PER_TICK {
                // Too many planning at once: wait a tick.
                motion.moving = false;
                motion_ref.set_if_neq(motion);
                status_ref.set_if_neq(status);
                continue;
            }
            thinks += 1;
            let planning = std::time::Instant::now();
            walker.stop();
            // Each role has its own planner; they share the tasks.
            let task = match (visitor, staff.as_deref_mut(), worker.as_deref_mut()) {
                (Some(visitor), ..) => customers::plan(
                    entity,
                    visitor,
                    &mut brain,
                    &mut status,
                    &mut walker,
                    &motion,
                    &world,
                    &stocks,
                    &mut commons,
                ),
                (None, Some(staff), Some(worker)) => staff::plan_staff(
                    entity,
                    &mut brain,
                    &mut status,
                    &mut walker,
                    &motion,
                    staff,
                    worker,
                    &world,
                    &mut board,
                    &mut commons,
                ),
                (None, ..) => Task::Loiter {
                    until: now + tuning::LOITER_TICKS.0,
                },
            };
            if let Some(seat) = task.seat() {
                commons.claims.seats.insert(seat, entity);
            }
            brain.set_task(task, now);
            commons.life.stats.plans += 1;
            commons.life.stats.plan_time += planning.elapsed();
        }
        let speed = match visitor {
            Some(_) => brain.walk_speed(),
            None => brain.walk_speed() * world.staff_walk(),
        };
        queue::switch_line(entity, &mut brain, &mut walker, motion.pos, &world, &mut commons, &stocks);
        match brain.task {
            Task::Think => {}
            Task::Loiter { until } => {
                motion.moving = false;
                if now >= until {
                    brain.set_task(Task::Think, now);
                }
            }
            Task::GoShop { object, need, .. } => {
                if !stocks.contains(object) {
                    // Bulldozed on the way.
                    *brain.attempts(need) += 1;
                    motion.moving = false;
                    brain.set_task(Task::Think, now);
                } else if world.is_broken(object) {
                    commons.claims.leave(object, entity);
                    set_thought(&mut status, Thought::Broken, now);
                    brain.mood.feel(needs::Feeling::Broken);
                    *brain.attempts(need) += 1;
                    brain.tried.push(object);
                    motion.moving = false;
                    brain.set_task(Task::Think, now);
                } else if commons.claims.place(object, entity).is_none()
                    && commons.lines.slot(&world, object, commons.claims.line_len(object)).is_none()
                {
                    walker.stop();
                    motion.moving = false;
                    set_thought(&mut status, Thought::QueueTooLong, now);
                    brain.mood.feel(needs::Feeling::LongWait);
                    *brain.attempts(need) += 1;
                    brain.tried.push(object);
                    brain.set_task(Task::Think, now);
                } else if !commons.claims.is_first(object, entity)
                    && queue::should_join(
                        &world,
                        commons.lines,
                        commons.claims,
                        object,
                        entity,
                        motion.pos,
                    )
                    && !commons.claims.join(object, entity)
                {
                    walker.stop();
                    brain.set_task(
                        Task::Queue {
                            object,
                            need,
                            since: now,
                        },
                        now,
                    );
                } else {
                    match walk(&mut walker, &mut motion, speed, &world) {
                        Step::Walking => {}
                        Step::Arrived => {
                            if commons.claims.join(object, entity) {
                                brain.set_task(
                                    Task::Buy {
                                        object,
                                        need,
                                        until: now + tuning::BUY_TICKS,
                                    },
                                    now,
                                );
                            } else {
                                brain.set_task(
                                    Task::Queue {
                                        object,
                                        need,
                                        since: now,
                                    },
                                    now,
                                );
                            }
                        }
                        Step::NoRoute => {
                            set_thought(&mut status, Thought::CannotReach, now);
                            brain.mood.feel(needs::Feeling::CannotReach);
                            *brain.attempts(need) += 1;
                            brain.tried.push(object);
                            brain.set_task(Task::Think, now);
                        }
                    }
                }
            }
            Task::Queue {
                object,
                need,
                since,
            } => {
                let slot = commons.claims.place(object, entity)
                    .and_then(|place| commons.lines.slot(&world, object, place));
                if !stocks.contains(object) {
                    motion.moving = false;
                    *brain.attempts(need) += 1;
                    brain.set_task(Task::Think, now);
                } else if world.is_broken(object) {
                    motion.moving = false;
                    commons.claims.leave(object, entity);
                    set_thought(&mut status, Thought::Broken, now);
                    brain.mood.feel(needs::Feeling::Broken);
                    *brain.attempts(need) += 1;
                    brain.tried.push(object);
                    brain.set_task(Task::Think, now);
                } else if commons.claims.is_first(object, entity) {
                    motion.moving = false;
                    let socket = view
                        .index
                        .get(object)
                        .map(|placed| world.use_spot(placed))
                        .unwrap_or(Pose::new(motion.pos, motion.heading));
                    let at_socket =
                        Vec2::new(motion.pos.x - socket.pos.x, motion.pos.z - socket.pos.z)
                            .length()
                            < 0.05;
                    if at_socket {
                        motion.heading = socket.yaw;
                        brain.set_task(
                            Task::Buy {
                                object,
                                need,
                                until: now + tuning::BUY_TICKS,
                            },
                            now,
                        );
                    } else if start_walk(&mut walker, motion.pos, socket, false, &world) {
                        brain.set_task(Task::GoShop { object, need, socket }, now);
                    } else {
                        commons.claims.leave(object, entity);
                        brain.tried.push(object);
                        *brain.attempts(need) += 1;
                        set_thought(&mut status, Thought::CannotReach, now);
                        brain.set_task(Task::Think, now);
                    }
                } else if now.saturating_sub(since) > brain.patience() || slot.is_none() {
                    motion.moving = false;
                    commons.claims.leave(object, entity);
                    brain.mood.feel(needs::Feeling::LongWait);
                    *brain.attempts(need) += 1;
                    brain.tried.push(object);
                    brain.set_task(Task::Think, now);
                } else if let Some(slot) = slot {
                    queue::move_to_slot(&mut walker, &mut motion, slot, speed, &world);
                }
            }
            Task::Buy {
                object,
                need,
                until,
            } => {
                motion.moving = false;
                if now >= until {
                    let at = world.tile_at(motion.pos);
                    let thought = purchase(
                        entity,
                        &peon.species,
                        object,
                        need,
                        at,
                        &mut brain,
                        &mut status,
                        &mut stocks,
                        &mut till,
                        &world,
                        commons.rng,
                    );
                    if thought == Thought::Satisfied {
                        commons.life.stats.kind_mut("").served += 1;
                    }
                    set_thought(&mut status, thought, now);
                    commons.claims.leave(object, entity);
                    brain.set_task(Task::Think, now);
                }
            }
            Task::GoRest { object, seat } => {
                if view.index.get(object).is_none() {
                    brain.set_task(Task::Think, now);
                } else {
                    match walk(&mut walker, &mut motion, speed, &world) {
                        Step::Walking => {}
                        Step::Arrived => {
                            if let Some(pose) = seat_pose(&world, object, seat) {
                                motion.pos = pose.pos;
                                motion.heading = pose.yaw;
                            }
                            let until = match staff.as_deref() {
                                Some(staff) => now + staff::break_ticks(staff),
                                None => {
                                    let (low, high) = tuning::REST_TICKS;
                                    now + commons.rng.u64(low..=high.max(low))
                                }
                            };
                            brain.set_task(
                                Task::Rest {
                                    object,
                                    seat,
                                    until,
                                },
                                now,
                            );
                        }
                        Step::NoRoute => brain.set_task(Task::Think, now),
                    }
                }
            }
            Task::Rest { object, until, .. } => {
                motion.moving = false;
                if let Some(staff) = staff.as_deref_mut() {
                    staff::recover(staff);
                } else {
                    let level = status.needs.rest as f32 - tuning::LOUNGE_REST_RELIEF;
                    status.needs.rest = level.max(0.0) as u8;
                }
                let gone = view.index.get(object).is_none();
                let rested = staff
                    .as_deref()
                    .is_some_and(|staff| staff.fatigue <= tuning::RESTED_FATIGUE);
                if now >= until || gone || rested {
                    if !gone {
                        commons.used.push(ObjectUsed {
                            object,
                            by: entity,
                            at: world.tile_at(motion.pos),
                        });
                        commons.life.stats.seat_uses += 1;
                        if visitor.is_some() {
                            brain.mood.feel(needs::Feeling::Relieved);
                            *brain.attempts(Need::Rest) = 0;
                        }
                    }
                    brain.set_task(Task::Think, now);
                }
            }
            Task::Wander => match walk(&mut walker, &mut motion, speed, &world) {
                Step::Walking => {}
                Step::Arrived | Step::NoRoute => {
                    let (low, high) = tuning::LOITER_TICKS;
                    brain.set_task(
                        Task::Loiter {
                            until: now + commons.rng.u64(low..=high.max(low)),
                        },
                        now,
                    );
                }
            },
            Task::GoHome => match walk(&mut walker, &mut motion, speed, &world) {
                Step::Walking => {}
                Step::Arrived => brain.set_task(
                    Task::Board {
                        until: now + tuning::BOARD_TICKS,
                    },
                    now,
                ),
                Step::NoRoute => {
                    let home = brain.home;
                    if !start_walk(&mut walker, motion.pos, home, false, &world) {
                        start_straight_walk(&mut walker, motion.pos, home, &world);
                    }
                }
            },
            Task::Board { until } => {
                motion.moving = false;
                if now >= until {
                    if let Some(ship) = home_ship {
                        commons.life.stats.boarded += 1;
                        commons.life.stats.satisfaction_total += brain.mood.published() as u64;
                        for (total, felt) in commons.life.stats.felt.iter_mut().zip(brain.mood.felt)
                        {
                            *total += felt as u32;
                        }
                        match peon.role {
                            PeonRole::Passenger { .. } => {
                                commands.trigger(PassengerBoarded { ship, peon: entity });
                            }
                            _ => commands.trigger(CrewBoarded { ship, peon: entity }),
                        }
                    }
                    commands.entity(entity).despawn();
                    continue;
                }
            }
            Task::Visit { room, need, stage } => {
                if visitor.is_some() {
                    visit::step(
                        entity,
                        &peon.species,
                        room,
                        need,
                        stage,
                        &mut brain,
                        &mut status,
                        &mut walker,
                        &mut motion,
                        speed,
                        &world,
                        &mut stocks,
                        &mut till,
                        &mut commons,
                    );
                } else {
                    brain.set_task(Task::Think, now);
                }
            }
            Task::Arrive
            | Task::ExitRoom { .. }
            | Task::GoWork { .. }
            | Task::Work { .. }
            | Task::GoLocker { .. }
            | Task::WaitForWork { .. }
            | Task::Break
            | Task::Strike
            | Task::Leave
            | Task::GoPost { .. }
            | Task::Serve { .. } => {
                if let (Some(staff), Some(worker)) = (staff.as_deref_mut(), worker.as_deref_mut()) {
                    let gone = staff::step_staff(
                        entity,
                        &mut brain,
                        &mut status,
                        &mut walker,
                        &mut motion,
                        speed,
                        staff,
                        worker,
                        &world,
                        &mut board,
                        &mut commons,
                    );
                    if gone {
                        commands.entity(entity).despawn();
                        continue;
                    }
                } else {
                    brain.set_task(Task::Think, now);
                }
            }
        }
        senses::notice(
            &mut brain,
            &mut status,
            &motion,
            visitor.is_some(),
            &world,
            commons.rng,
        );
        if let (Some(staff), Some(worker)) = (staff.as_deref_mut(), worker.as_deref_mut()) {
            staff::upkeep(staff, worker, &brain, &motion, &world);
        }
        status.activity = brain.task.activity(motion.moving);
        if visitor.is_some() {
            status.satisfaction = brain.mood.published();
        }
        if !motion.moving {
            motion.speed = brain.speed;
        }
        // The seat or post they are on, for the client to pose them.
        let on = visit::occupying(&brain.task, &world);
        let same = match (&on, occupying) {
            (Some((object, socket, sitting)), Some(now_on)) => {
                now_on.object == *object && now_on.socket == *socket && now_on.sitting == *sitting
            }
            (None, None) => true,
            _ => false,
        };
        if !same {
            match on {
                Some((object, socket, sitting)) => {
                    commands.entity(entity).insert(Occupying {
                        object,
                        socket,
                        sitting,
                    });
                }
                None => {
                    commands.entity(entity).remove::<Occupying>();
                }
            }
        }
        motion_ref.set_if_neq(motion);
        status_ref.set_if_neq(status);
    }
    if !used.is_empty() {
        used_writer.write_batch(used);
    }
    life.stats.tick_time += ticking.elapsed();
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod room_tests;

fn publish_restroom_occupancy(
    mut commands: Commands,
    life: Res<RoomLife>,
    rooms: Query<(Entity, &protocol::rooms::Room, Has<protocol::rooms::RestroomOccupied>)>,
) {
    for (entity, room, marked) in &rooms {
        let occupied = life.occupied_restrooms.contains(&room.id);
        if occupied && !marked {
            commands.entity(entity).insert(protocol::rooms::RestroomOccupied);
        } else if marked && !occupied {
            commands.entity(entity).remove::<protocol::rooms::RestroomOccupied>();
        }
    }
}
