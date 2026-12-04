//! Shared types for the `peons` crate: species definitions and the
//! replicated components of everything that walks.
//!
//! The `peons` crate registers these with replicon and owns the rules.

use bevy::ecs::entity::MapEntities;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::coords::TilePos;
use crate::defs::AssetCategory;
use crate::economy::Money;
use crate::jobs::{JobKind, StaffRole};
use crate::rooms::{RoomId, RoomNeed};

/// An entry in `species.ron`. One per character model.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpeciesDef {
    /// Stable id, used in [`Peon::species`] and save files.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Model id under `assets/models/characters/`.
    pub model: String,
    /// Walking speed in metres per second.
    pub walk_speed: f32,
    /// How thirsty a typical member arrives, 0 to 100.
    pub thirst: u8,
    /// How hungry a typical member arrives, 0 to 100.
    pub hunger: u8,
    /// Given names to draw from. A built-in list when empty.
    #[serde(default)]
    pub names: Vec<String>,
    /// How fast each need grows while ashore.
    #[serde(default)]
    pub growth: NeedGrowth,
}

/// How fast each need grows while a visitor is ashore, in points per game
/// hour (150 ticks). Needs run 0 to 100; a visitor goes looking at 45.
///
/// Crew on a quick stop grow only the first three at these rates and the
/// leisure needs (rest, fun, shopping) much more slowly; passengers on a
/// layover grow all six (see `peons::tuning`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NeedGrowth {
    pub thirst: f32,
    pub hunger: f32,
    pub toilet: f32,
    pub rest: f32,
    pub fun: f32,
    pub shopping: f32,
}

impl Default for NeedGrowth {
    fn default() -> Self {
        Self {
            thirst: 6.0,
            hunger: 5.0,
            toilet: 7.0,
            rest: 4.0,
            fun: 5.0,
            shopping: 4.0,
        }
    }
}

impl NeedGrowth {
    /// The rate for `need`, in points per game hour.
    pub fn get(&self, need: Need) -> f32 {
        match need {
            Need::Thirst => self.thirst,
            Need::Hunger => self.hunger,
            Need::Toilet => self.toilet,
            Need::Rest => self.rest,
            Need::Fun => self.fun,
            Need::Shopping => self.shopping,
        }
    }
}

impl SpeciesDef {
    /// Path of the exported model, relative to the assets folder.
    pub fn model_path(&self) -> String {
        format!(
            "models/{}/{}.glb",
            AssetCategory::Characters.dir(),
            self.model
        )
    }

    /// Path of the asset pipeline's sidecar, relative to the assets folder.
    pub fn meta_path(&self) -> String {
        format!(
            "models/{}/{}.meta.ron",
            AssetCategory::Characters.dir(),
            self.model
        )
    }
}

/// Why a peon is at the port.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, MapEntities)]
pub enum PeonRole {
    /// Crew of a visiting ship. Comes ashore at the ship's ramp and must be
    /// back aboard before it leaves.
    Crew {
        #[entities]
        #[serde(with = "crate::entity_serde")]
        ship: Entity,
    },
    /// Hired by the port. Takes jobs for its role from the job board. The
    /// rest of what the UI needs is in [`StaffMember`] and [`StaffRoster`].
    Staff { role: StaffRole },
    /// A passenger of a visiting ship on a layover. Comes ashore at the
    /// ship's ramp with time to kill and money to spend, uses the port's
    /// rooms, and must be back aboard before the ship leaves.
    Passenger {
        #[entities]
        #[serde(with = "crate::entity_serde")]
        ship: Entity,
    },
}

impl PeonRole {
    /// The ship a visitor came on: crew or passenger.
    pub fn ship(&self) -> Option<Entity> {
        match *self {
            PeonRole::Crew { ship } | PeonRole::Passenger { ship } => Some(ship),
            PeonRole::Staff { .. } => None,
        }
    }

    /// Whether this is a paying visitor (crew or passenger) rather than staff.
    pub fn is_customer(&self) -> bool {
        self.ship().is_some()
    }
}

/// Anything that walks. Spawned by the server with `Replicated`.
#[derive(Component, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Peon {
    /// Species id in `species.ron`.
    pub species: String,
    pub name: String,
    #[entities]
    pub role: PeonRole,
}

/// Where a peon is. Replicated, and only touched when it changes.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct PeonMotion {
    /// Feet, in Bevy space.
    pub pos: Vec3,
    /// Facing about +Y, in radians. 0 faces +Z.
    pub heading: f32,
    pub moving: bool,
    /// Walking speed in metres per second while `moving`, for pacing the
    /// walk animation and smoothing between updates.
    pub speed: f32,
}

/// What a peon is doing, for the UI and animation.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub enum Activity {
    #[default]
    Idle,
    Walking,
    /// Waiting for someone else to finish at an object.
    Queuing,
    /// At an object, paying.
    Buying,
    /// Sitting or loitering near a bench.
    Resting,
    /// Going up the ramp into the ship.
    Boarding,
    /// Staff doing a job from the job board.
    Working,
    /// Lost their footing on a filthy floor. A short pause.
    Stumbling,
    /// On a seat: resting in a lounge, waiting for a meal. Pose the peon
    /// seated on the socket named by its [`Occupying`].
    Sitting,
    /// Eating or drinking, seated (with an [`Occupying`] seat) or standing.
    Eating,
    /// Looking over a shelf or rack before buying.
    Browsing,
    /// In a toilet stall.
    UsingToilet,
    /// At a sink.
    Washing,
    /// At an arcade cabinet or a jukebox.
    Playing,
    /// Staff at their post: a clerk behind a counter, a cook at the grill.
    Serving,
}

impl Activity {
    pub fn label(self) -> &'static str {
        match self {
            Activity::Idle => "Idle",
            Activity::Walking => "Walking",
            Activity::Queuing => "Queuing",
            Activity::Buying => "Buying",
            Activity::Resting => "Resting",
            Activity::Boarding => "Boarding",
            Activity::Working => "Working",
            Activity::Stumbling => "Stumbling",
            Activity::Sitting => "Sitting",
            Activity::Eating => "Eating",
            Activity::Browsing => "Browsing",
            Activity::UsingToilet => "In the loo",
            Activity::Washing => "Washing up",
            Activity::Playing => "Having fun",
            Activity::Serving => "Serving",
        }
    }
}

/// One need.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Need {
    Thirst,
    Hunger,
    Toilet,
    Rest,
    Fun,
    Shopping,
}

impl Need {
    pub const COUNT: usize = 6;

    pub const ALL: [Need; Need::COUNT] = [
        Need::Thirst,
        Need::Hunger,
        Need::Toilet,
        Need::Rest,
        Need::Fun,
        Need::Shopping,
    ];

    /// Position in [`Need::ALL`], for per-need arrays.
    pub fn index(self) -> usize {
        match self {
            Need::Thirst => 0,
            Need::Hunger => 1,
            Need::Toilet => 2,
            Need::Rest => 3,
            Need::Fun => 4,
            Need::Shopping => 5,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Need::Thirst => "Thirst",
            Need::Hunger => "Hunger",
            Need::Toilet => "Toilet",
            Need::Rest => "Rest",
            Need::Fun => "Fun",
            Need::Shopping => "Shopping",
        }
    }

    /// The room need that serves this one. Visitors also find fun in rooms
    /// that serve rest (lounges) when they hold something fun.
    pub fn room_need(self) -> RoomNeed {
        match self {
            Need::Thirst => RoomNeed::Thirst,
            Need::Hunger => RoomNeed::Hunger,
            Need::Toilet => RoomNeed::Toilet,
            Need::Rest => RoomNeed::Rest,
            Need::Fun => RoomNeed::Fun,
            Need::Shopping => RoomNeed::Shopping,
        }
    }
}

/// Need levels, 0 (content) to 100 (desperate), for bars in the UI.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Needs {
    pub thirst: u8,
    pub hunger: u8,
    #[serde(default)]
    pub toilet: u8,
    #[serde(default)]
    pub rest: u8,
    #[serde(default)]
    pub fun: u8,
    #[serde(default)]
    pub shopping: u8,
}

impl Needs {
    pub fn get(&self, need: Need) -> u8 {
        match need {
            Need::Thirst => self.thirst,
            Need::Hunger => self.hunger,
            Need::Toilet => self.toilet,
            Need::Rest => self.rest,
            Need::Fun => self.fun,
            Need::Shopping => self.shopping,
        }
    }

    pub fn set(&mut self, need: Need, value: u8) {
        let slot = match need {
            Need::Thirst => &mut self.thirst,
            Need::Hunger => &mut self.hunger,
            Need::Toilet => &mut self.toilet,
            Need::Rest => &mut self.rest,
            Need::Fun => &mut self.fun,
            Need::Shopping => &mut self.shopping,
        };
        *slot = value.min(100);
    }
}

/// A thought bubble.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Thought {
    Thirsty,
    Hungry,
    /// The price was above what they would pay.
    TooExpensive,
    /// They got there and it was sold out.
    OutOfStock,
    /// Bought what they wanted.
    Satisfied,
    /// Nothing that sells what they want can be walked to.
    CannotReach,
    /// Walked through filth or past a pest nest. Less willing to spend.
    Disgusted,
    /// Slipped on a grimy floor.
    Slipped,
    /// Staff whose wages were not paid. They stop working until paid.
    Unpaid,
    /// Staff who need a break; visitors who want a sit down.
    Tired,
    /// The object they came to use is out of order.
    Broken,
    /// Needs the loo. A need, like thirst.
    NeedsToilet,
    /// Every seat was taken, so they ate standing up.
    NowhereToSit,
    /// The bay has nobody serving: its clerk or cook is on a break or away.
    NoStaff,
    /// A meal eaten seated in a good diner.
    GreatMeal,
    /// Wants something fun to do. A need, like thirst.
    Bored,
    /// Gave up on a line that was not moving, or did not join one that was
    /// already out of the door.
    QueueTooLong,
}

impl Thought {
    pub fn label(self) -> &'static str {
        match self {
            Thought::Thirsty => "Thirsty",
            Thought::Hungry => "Hungry",
            Thought::TooExpensive => "Too expensive!",
            Thought::OutOfStock => "Sold out!",
            Thought::Satisfied => "Satisfied",
            Thought::CannotReach => "Can't get there",
            Thought::Disgusted => "Disgusting!",
            Thought::Slipped => "Whoa!",
            Thought::Unpaid => "Where's my pay?",
            Thought::Tired => "Need a break",
            Thought::Broken => "Out of order!",
            Thought::NeedsToilet => "Need the loo",
            Thought::NowhereToSit => "Nowhere to sit!",
            Thought::NoStaff => "Nobody serving!",
            Thought::GreatMeal => "Great meal!",
            Thought::Bored => "Bored",
            Thought::QueueTooLong => "Queue's too long!",
        }
    }

    /// Whether the thought is a complaint.
    pub fn is_bad(self) -> bool {
        matches!(
            self,
            Thought::TooExpensive
                | Thought::OutOfStock
                | Thought::CannotReach
                | Thought::Disgusted
                | Thought::Slipped
                | Thought::Unpaid
                | Thought::Broken
                | Thought::NowhereToSit
                | Thought::NoStaff
                | Thought::QueueTooLong
        )
    }

    /// Whether the thought says a visit went well.
    pub fn is_good(self) -> bool {
        matches!(self, Thought::Satisfied | Thought::GreatMeal)
    }
}

/// What a peon is doing and feeling. Replicated, and only touched when it
/// changes.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct PeonStatus {
    pub activity: Activity,
    pub needs: Needs,
    pub thought: Option<Thought>,
    /// Game tick the current thought began.
    pub thought_started: u64,
    /// How the visit is going, 0 (furious) to 100 (delighted), from
    /// everything that has happened to the visitor so far: served quickly,
    /// good rooms, a nice meal, against queues, nobody serving, nowhere to
    /// sit, filth, no toilet. Visitors arrive at 60. Staff stay at 0.
    #[serde(default)]
    pub satisfaction: u8,
}

/// Which socket of which object a peon is on: a seat, a toilet or an arcade
/// cabinet's `use` socket, a counter's `staff` socket. Replicated while the
/// peon is there, removed when it leaves, so the client can pose it: seated
/// at the socket's height when `sitting`, facing the socket's way.
#[derive(Component, Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Occupying {
    /// The placed object.
    #[entities]
    #[serde(with = "crate::entity_serde")]
    pub object: Entity,
    /// The socket's name in the object's model sidecar: `seat_2`, `use`,
    /// `staff`.
    pub socket: String,
    /// Seated on it, rather than standing at it.
    pub sitting: bool,
}

/// A peon finished using an object without buying anything there: a toilet,
/// a sink, a seat, an arcade cabinet or a jukebox. Server only; registered
/// by the `peons` crate. The mess systems turn use into wear and grime.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct ObjectUsed {
    pub object: Entity,
    /// The peon that used it.
    pub by: Entity,
    /// The tile the peon stood or sat on.
    pub at: TilePos,
}

// ---------------------------------------------------------------------------
// Staff

/// An entry in `staff.ron`: what one role costs to hire and to keep.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StaffDef {
    pub role: StaffRole,
    /// Display name of the role, such as "Janitor".
    pub name: String,
    /// Paid once, when hired.
    pub hire_fee: Money,
    /// Paid every day at the day rollover.
    pub wage: Money,
    /// Flavour text for the UI.
    #[serde(default)]
    pub description: String,
}

/// A staff member's number, given when hired and never reused.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub struct StaffId(pub u32);

/// What a staff member is up to, for the roster.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub enum StaffState {
    /// Just hired, walking in to start.
    #[default]
    Arriving,
    /// Waiting for work near a locker.
    Idle,
    /// Walking to a job.
    Travelling,
    /// Doing a job.
    Working,
    /// Taking a break.
    OnBreak,
    /// Not paid at the last rollover. Stands about until paid.
    Unpaid,
    /// Fired, walking off the site.
    Leaving,
}

impl StaffState {
    pub fn label(self) -> &'static str {
        match self {
            StaffState::Arriving => "Arriving",
            StaffState::Idle => "Waiting for work",
            StaffState::Travelling => "On the way",
            StaffState::Working => "Working",
            StaffState::OnBreak => "On a break",
            StaffState::Unpaid => "Unpaid",
            StaffState::Leaving => "Leaving",
        }
    }
}

/// A staff member's place on the payroll. Replicated on the staff peon, next
/// to its [`Peon`] (whose role is [`PeonRole::Staff`]).
#[derive(Component, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct StaffMember {
    pub id: StaffId,
    pub role: StaffRole,
    pub state: StaffState,
    /// The kind of job in hand, if any.
    pub job: Option<JobKind>,
    /// Paid every day at the rollover.
    pub wage: Money,
    /// How much they need a break, 0 (fresh) to 100 (exhausted).
    pub fatigue: u8,
    /// Game day they were hired.
    pub hired_day: u64,
    /// The room a clerk or cook is assigned to, if any.
    #[serde(default)]
    pub room: Option<RoomId>,
}

/// One line of the [`StaffRoster`].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RosterEntry {
    pub id: StaffId,
    pub name: String,
    /// Species id in `species.ron`.
    pub species: String,
    pub role: StaffRole,
    pub state: StaffState,
    pub job: Option<JobKind>,
    pub wage: Money,
    pub fatigue: u8,
    /// The room a clerk or cook is assigned to, if any. Set automatically
    /// for a new hire, changed with [`StaffCommand::Assign`].
    #[serde(default)]
    pub room: Option<RoomId>,
}

/// Everyone on the payroll, in hiring order. A replicated resource owned by
/// the server.
#[derive(Resource, Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct StaffRoster {
    pub staff: Vec<RosterEntry>,
    /// The wages due at the next day rollover.
    pub wages_due: Money,
    /// The wallet could not cover the last payroll; unpaid staff stop work
    /// until the next one it can.
    pub unpaid: bool,
}

impl StaffRoster {
    pub fn get(&self, id: StaffId) -> Option<&RosterEntry> {
        self.staff.iter().find(|entry| entry.id == id)
    }

    pub fn count(&self, role: StaffRole) -> usize {
        self.staff.iter().filter(|entry| entry.role == role).count()
    }

    /// The staff assigned to `room`, in hiring order.
    pub fn assigned_to(&self, room: RoomId) -> impl Iterator<Item = &RosterEntry> + '_ {
        self.staff
            .iter()
            .filter(move |entry| entry.room == Some(room))
    }
}

/// A client's request to hire, fire, assign or move staff. The server validates it
/// and applies it or answers with [`crate::feedback::CommandRejected`].
///
/// Registered as a replicon client message by the `peons` crate.
#[derive(Message, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum StaffCommand {
    /// Hire one staff member of `role`, paying its hire fee now. Refused if
    /// the wallet cannot cover the fee. A new clerk or cook is assigned to
    /// the nearest room that needs one.
    Hire { role: StaffRole },
    /// Let one staff member go. They drop what they are doing and walk off.
    Fire { staff: StaffId },
    /// Put a clerk or cook to work in `room`. Refused for other roles and
    /// for rooms that have no use for the role: clerks work rooms served at
    /// a counter, cooks rooms with a cooker or that need a cook.
    Assign { staff: StaffId, room: RoomId },
    /// Take a clerk or cook off their room. They wait by a locker, and are
    /// not assigned automatically again until given a room.
    Unassign { staff: StaffId },
    /// Hire one staff member of `role` and set them down standing on
    /// `tile`, paying the hire fee now: the player drops a new hire from the
    /// cursor. Refused, with nothing charged, if the tile is off the site,
    /// not walkable or shut off from the rest of the port, or if the wallet
    /// cannot cover the fee. A new clerk or cook is assigned to the nearest
    /// room that needs one, as with [`StaffCommand::Hire`].
    HireAt { role: StaffRole, tile: TilePos },
    /// Pick a staff member up and set them down on `tile`. They drop the job
    /// in hand (it goes back on the board) and decide afresh from there; a
    /// clerk or cook keeps their room and walks back to it. Refused for
    /// staff who have been let go, and for tiles [`StaffCommand::HireAt`]
    /// would refuse.
    Move { staff: StaffId, tile: TilePos },
}

/// Ordered floor markings, keyed by the tile where the first customer stands.
#[derive(Resource, Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct QueueLanes(pub std::collections::BTreeMap<TilePos, Vec<TilePos>>);

pub const MAX_QUEUE_TILES: usize = 64;

#[derive(Message, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum QueuePaint {
    /// Start a lane, or replace the portion from an existing mark to its tail.
    Paint(Vec<TilePos>),
    Erase(TilePos),
}
