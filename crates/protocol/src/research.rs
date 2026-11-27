//! Shared types for the `research` crate. Research: points, projects, the things they unlock, and the modifiers they grant.
//!
//! - **Points**: every research bench makes points while research is
//!   funded. [`Funding`] is a port-wide setting with a cost per game day.
//! - **Projects** are [`ProjectDef`]s in `assets/data/research.ron`. One is
//!   active at a time, with a queue behind it; points go to the active one.
//! - **Effects** of a completed project are typed: [`Effect::Unlock`] lets
//!   an object be built, [`Effect::UnlockRoom`] lets a room type be
//!   designated, [`Effect::Factor`] and [`Effect::Bonus`] change
//!   [`Modifiers`] other crates apply, [`Effect::RoomQuality`] raises the
//!   quality of every room of a type, and [`Effect::Capability`] gives the
//!   port a [`Capability`] flag for systems still to come.
//!
//! The `research` crate registers these with replicon and owns the rules.

use std::collections::{BTreeMap, BTreeSet};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::economy::Money;
use crate::profile::{ClassRank, ProfileDefs};

// ---------------------------------------------------------------------------
// Data: `assets/data/research.ron`

/// `assets/data/research.ron`: every project, in display order.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ResearchDefs {
    pub projects: Vec<ProjectDef>,
}

impl ResearchDefs {
    pub fn project(&self, id: &str) -> Option<&ProjectDef> {
        self.projects.iter().find(|p| p.id == id)
    }

    /// Display name of a project, or its id if unknown.
    pub fn name<'a>(&'a self, id: &'a str) -> &'a str {
        self.project(id).map_or(id, |p| p.name.as_str())
    }

    /// Projects that become available to research at `class`: the reward
    /// list a class shows. Planned ones included, for "coming later".
    pub fn opened_by<'a>(
        &'a self,
        class: ClassRank,
        classes: &'a ProfileDefs,
    ) -> impl Iterator<Item = &'a ProjectDef> + 'a {
        self.projects
            .iter()
            .filter(move |p| classes.rank_of(&p.class) == Some(class))
    }

    /// Non-planned projects whose effects unlock `object`.
    pub fn unlocking(&self, object: &str) -> impl Iterator<Item = &ProjectDef> + '_ {
        let object = object.to_owned();
        self.projects
            .iter()
            .filter(move |p| !p.planned && p.unlocks().any(|o| o == object))
    }

    /// Non-planned projects whose effects unlock the room type `room`.
    pub fn unlocking_room(&self, room: &str) -> impl Iterator<Item = &ProjectDef> + '_ {
        let room = room.to_owned();
        self.projects
            .iter()
            .filter(move |p| !p.planned && p.unlocks_rooms().any(|r| r == room))
    }
}

/// The three branches of the tree, as the UI shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Branch {
    /// Attracts more and better ships: appeal, reputation, arrivals.
    Profile,
    /// Makes the port work faster or cheaper.
    Efficiency,
    /// Lets the port do something new: new objects, new capabilities.
    Capability,
}

impl Branch {
    pub const ALL: [Branch; 3] = [Branch::Profile, Branch::Efficiency, Branch::Capability];

    pub fn label(self) -> &'static str {
        match self {
            Branch::Profile => "Profile",
            Branch::Efficiency => "Efficiency",
            Branch::Capability => "Capability",
        }
    }
}

/// One research project in `research.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectDef {
    /// Stable id, used in commands, objectives and save files.
    pub id: String,
    /// Display name: "Refrigeration".
    pub name: String,
    pub branch: Branch,
    /// One funny line for the UI.
    #[serde(default)]
    pub description: String,
    /// Research points to complete it.
    pub cost: u32,
    /// Projects that must be completed first, by id.
    #[serde(default)]
    pub requires: Vec<String>,
    /// The lowest port class, by id in `port_classes.ron`, at which it can
    /// be researched.
    pub class: String,
    #[serde(default)]
    pub effects: Vec<Effect>,
    /// A placeholder for something not in the game yet. Shown as "coming
    /// later" and cannot be researched. Its `Unlock` effects lock nothing.
    #[serde(default)]
    pub planned: bool,
}

impl ProjectDef {
    /// Objects its effects unlock.
    pub fn unlocks(&self) -> impl Iterator<Item = &str> {
        self.effects.iter().filter_map(|effect| match effect {
            Effect::Unlock(object) => Some(object.as_str()),
            _ => None,
        })
    }

    /// Room types its effects unlock.
    pub fn unlocks_rooms(&self) -> impl Iterator<Item = &str> {
        self.effects.iter().filter_map(|effect| match effect {
            Effect::UnlockRoom(room) => Some(room.as_str()),
            _ => None,
        })
    }
}

/// What a completed project does. In RON: `Unlock("neon_sign")`,
/// `UnlockRoom("diner")`, `Factor(fuel_flow_rate, 1.25)`,
/// `Bonus(reputation, 3)`, `RoomQuality("diner", 10)`,
/// `Capability(customs)`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Effect {
    /// The object, by id in `objects.ron`, can be built. Any object named
    /// by a non-planned project's `Unlock` cannot be built until one such
    /// project is done (or a port class that also unlocks it is reached).
    Unlock(String),
    /// The room type, by id in `rooms.ron`, can be designated. Works like
    /// [`Effect::Unlock`]: a type named by a non-planned project's
    /// `UnlockRoom`, or by a class's `unlock_rooms`, is locked until one of
    /// them is reached.
    UnlockRoom(String),
    /// Every room of the type, by id in `rooms.ron`, gains this many
    /// quality points, fed to the rooms crate as its research term with
    /// `protocol::rooms::SetRoomQuality`. Several projects on one type add up.
    RoomQuality(String, i16),
    /// Multiplies a [`Factor`]. Several projects on one factor multiply.
    Factor(Factor, f32),
    /// Adds to a [`Bonus`]. Several projects on one bonus add up.
    Bonus(Bonus, f32),
    /// The port gains a capability flag.
    Capability(Capability),
}

// ---------------------------------------------------------------------------
// Modifiers

/// A multiplier other systems apply. Neutral value 1.0; projects on the same
/// factor multiply together. Read with [`Modifiers::get`].
///
/// Each variant says where it must be applied. The research crate only
/// publishes these; the owning crates apply them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Factor {
    /// `ships::fuel_ships`: litres pumped per tick are
    /// `tuning::FUEL_LITRES_PER_TICK * factor`. Carry the fraction from tick
    /// to tick so 1.25 pumps 5 litres a tick on average.
    FuelFlowRate,
    /// `economy::new_stock`: the capacity of every slot whose good is
    /// `GoodKind::Fuel` is `StockDef::capacity * factor`, rounded. Existing
    /// tanks take the new capacity when the factor changes.
    TankCapacity,
    /// `economy::new_stock`: the capacity of every slot whose good is not
    /// fuel is `StockDef::capacity * factor`, rounded. Existing shelves take
    /// the new capacity when the factor changes.
    ShelfCapacity,
    /// `economy::place_order`: an order costs `wholesale * factor` per
    /// unit (`economy::unit_cost`). The same scaled cost is the cost of
    /// goods in `economy::sell`, so margins stay honest.
    WholesaleCost,
    /// `economy::place_order`: an order is due `tuning::DELIVERY_TICKS *
    /// factor` ticks after it is placed, rounded. Below 1 is faster.
    RestockDeliveryTime,
    /// Customers will pay more. `economy::choose_purchase` multiplies the
    /// customer's tolerance (drawn with `economy::price_tolerance`) by it
    /// when they decide, given the `economy::Till`'s goods
    /// (`&till.data`), which carry the modifiers; and a captain's fuel price
    /// limit drawn in `ships::new_ship` is multiplied by it.
    PriceTolerance,
    /// `peons`: the walking speed of staff (`PeonRole::Staff`) is the
    /// species' `walk_speed * factor`. Crew are not affected.
    StaffWalkSpeed,
    /// `peons`/`jobs`: work a staff member does per tick on a job is
    /// multiplied by it, so a job of `work` ticks takes `work / factor`.
    StaffWorkSpeed,
    /// `grime`: grime and litter added by foot traffic and ship exhaust are
    /// multiplied by it. Below 1 is cleaner.
    GrimeBuildup,
    /// `wear`: wear added to objects, by use and by time, is multiplied by
    /// it. Below 1 means fewer breakdowns.
    WearRate,
    /// `pests`: nest population growth and the chance of a new nest are
    /// multiplied by it. Below 1 is fewer pests.
    PestGrowth,
    /// Already folded into `protocol::profile::PortProfile::traffic_multiplier`
    /// by the profile crate. Ships apply `traffic_multiplier` and must not
    /// apply this again.
    ShipArrivalRate,
    /// `ships::mean_arrival_ticks`: the landing-fee scale is
    /// `tuning::LANDING_FEE_SCALE * factor`, so the same fee scares fewer
    /// ships away.
    LandingFeeTolerance,
    /// Applied by the research crate: points per day are multiplied by it.
    ResearchSpeed,
    /// Applied by the profile crate: the port's appeal from installed
    /// objects is multiplied by it.
    Appeal,
}

impl Factor {
    pub const ALL: [Factor; 15] = [
        Factor::FuelFlowRate,
        Factor::TankCapacity,
        Factor::ShelfCapacity,
        Factor::WholesaleCost,
        Factor::RestockDeliveryTime,
        Factor::PriceTolerance,
        Factor::StaffWalkSpeed,
        Factor::StaffWorkSpeed,
        Factor::GrimeBuildup,
        Factor::WearRate,
        Factor::PestGrowth,
        Factor::ShipArrivalRate,
        Factor::LandingFeeTolerance,
        Factor::ResearchSpeed,
        Factor::Appeal,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Factor::FuelFlowRate => "Fuel pump flow",
            Factor::TankCapacity => "Tank capacity",
            Factor::ShelfCapacity => "Shelf capacity",
            Factor::WholesaleCost => "Wholesale cost",
            Factor::RestockDeliveryTime => "Restock delivery time",
            Factor::PriceTolerance => "Customer price tolerance",
            Factor::StaffWalkSpeed => "Staff walking speed",
            Factor::StaffWorkSpeed => "Staff work speed",
            Factor::GrimeBuildup => "Grime build-up",
            Factor::WearRate => "Wear rate",
            Factor::PestGrowth => "Pest growth",
            Factor::ShipArrivalRate => "Ship arrivals",
            Factor::LandingFeeTolerance => "Landing fee tolerance",
            Factor::ResearchSpeed => "Research speed",
            Factor::Appeal => "Appeal",
        }
    }

    /// Whether a factor above 1 is good for the port. Wholesale cost,
    /// delivery time, grime, wear and pests are better below 1.
    pub fn higher_is_better(self) -> bool {
        !matches!(
            self,
            Factor::WholesaleCost
                | Factor::RestockDeliveryTime
                | Factor::GrimeBuildup
                | Factor::WearRate
                | Factor::PestGrowth
        )
    }
}

/// An amount other systems add. Neutral value 0.0; projects on the same
/// bonus add up. Read with [`Modifiers::get`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Bonus {
    /// Applied by the profile crate: points added to the reputation target
    /// before it is clamped to 0..100. Shown as the `Research` term.
    Reputation,
    /// Applied by the profile crate: appeal added after [`Factor::Appeal`].
    Appeal,
}

impl Bonus {
    pub const ALL: [Bonus; 2] = [Bonus::Reputation, Bonus::Appeal];

    pub fn label(self) -> &'static str {
        match self {
            Bonus::Reputation => "Reputation",
            Bonus::Appeal => "Appeal",
        }
    }
}

/// A key of [`Modifiers`]: a [`Factor`] (multiplies, neutral 1.0) or a
/// [`Bonus`] (adds, neutral 0.0). The key's type decides which, so the two
/// cannot be mixed up.
pub trait ModifierKey: Copy {
    /// The value when no project touches the key.
    const NEUTRAL: f32;
    fn lookup(self, modifiers: &Modifiers) -> Option<f32>;
}

impl ModifierKey for Factor {
    const NEUTRAL: f32 = 1.0;
    fn lookup(self, modifiers: &Modifiers) -> Option<f32> {
        modifiers.factors.get(&self).copied()
    }
}

impl ModifierKey for Bonus {
    const NEUTRAL: f32 = 0.0;
    fn lookup(self, modifiers: &Modifiers) -> Option<f32> {
        modifiers.bonuses.get(&self).copied()
    }
}

/// Every modifier completed research grants. A replicated resource owned by
/// the server. Keys no project touches are absent and read as neutral.
#[derive(Resource, Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Modifiers {
    pub factors: BTreeMap<Factor, f32>,
    pub bonuses: BTreeMap<Bonus, f32>,
}

impl Modifiers {
    /// A factor (1.0 when untouched) or a bonus (0.0 when untouched):
    /// `modifiers.get(Factor::FuelFlowRate)`, `modifiers.get(Bonus::Reputation)`.
    pub fn get<K: ModifierKey>(&self, key: K) -> f32 {
        key.lookup(self).unwrap_or(K::NEUTRAL)
    }

    /// Applies one effect. Unlocks, room quality and capabilities are not
    /// modifiers and are ignored here.
    pub fn apply(&mut self, effect: &Effect) {
        match *effect {
            Effect::Factor(factor, by) => *self.factors.entry(factor).or_insert(1.0) *= by,
            Effect::Bonus(bonus, add) => *self.bonuses.entry(bonus).or_insert(0.0) += add,
            Effect::Unlock(_)
            | Effect::UnlockRoom(_)
            | Effect::RoomQuality(..)
            | Effect::Capability(_) => {}
        }
    }
}

// ---------------------------------------------------------------------------
// Capabilities

/// Something the port can do once researched, for systems still to come.
/// Projects granting one are usually `planned` until the system exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    /// May store and handle hazardous cargo.
    HazardousCargo,
    /// Repairs visiting ships.
    ShipRepairs,
    /// Takes a second, larger ship size.
    LargeShips,
    /// Processes arrivals through customs.
    Customs,
    /// Handles passengers' baggage.
    Baggage,
    /// Hosts passengers in a lounge.
    Passengers,
    /// Runs rooms with an ammonia atmosphere.
    AmmoniaAtmosphere,
}

impl Capability {
    pub fn label(self) -> &'static str {
        match self {
            Capability::HazardousCargo => "Handles hazardous cargo",
            Capability::ShipRepairs => "Repairs ships",
            Capability::LargeShips => "Takes large ships",
            Capability::Customs => "Customs",
            Capability::Baggage => "Baggage handling",
            Capability::Passengers => "Passenger service",
            Capability::AmmoniaAtmosphere => "Ammonia atmosphere",
        }
    }
}

/// Every capability the port has. A replicated resource owned by the server.
#[derive(Resource, Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct PortCapabilities {
    pub flags: BTreeSet<Capability>,
}

impl PortCapabilities {
    pub fn has(&self, capability: Capability) -> bool {
        self.flags.contains(&capability)
    }
}

// ---------------------------------------------------------------------------
// Unlocks

/// What it takes to build a locked object or designate a locked room type:
/// any one of `projects` done, or the port reaching `class`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ObjectLock {
    /// Non-planned projects that unlock it, by id.
    pub projects: Vec<String>,
    /// The lowest class that unlocks it, if a class does.
    pub class: Option<ClassRank>,
}

impl ObjectLock {
    /// Why it cannot be built, for the player: "Needs research: Neon
    /// Dreams" or "Needs port class: Truck Stop".
    pub fn reason(&self, research: &ResearchDefs, classes: &ProfileDefs) -> String {
        let projects: Vec<&str> = self.projects.iter().map(|id| research.name(id)).collect();
        match (projects.is_empty(), self.class) {
            (false, None) => format!("Needs research: {}", projects.join(" or ")),
            (true, Some(class)) => format!("Needs port class: {}", classes.class_name(class)),
            (false, Some(class)) => format!(
                "Needs research: {}, or port class: {}",
                projects.join(" or "),
                classes.class_name(class)
            ),
            (true, None) => "Locked".to_owned(),
        }
    }
}

/// Which objects can be built. A replicated resource owned by the server,
/// for the build menu.
///
/// An object no rule mentions is always unlocked, so objects added later
/// never become unbuildable by accident.
#[derive(Resource, Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ObjectUnlocks {
    /// Every object in `objects.ron` that can be built now.
    pub unlocked: BTreeSet<String>,
    /// Every object that cannot, and what it needs.
    pub locked: BTreeMap<String, ObjectLock>,
}

impl ObjectUnlocks {
    pub fn is_unlocked(&self, object: &str) -> bool {
        !self.locked.contains_key(object)
    }

    pub fn lock(&self, object: &str) -> Option<&ObjectLock> {
        self.locked.get(object)
    }
}

/// What it takes to designate a locked room type. The same rule as for
/// objects.
pub type RoomLock = ObjectLock;

/// Which room types can be designated. A replicated resource owned by the
/// server, next to [`ObjectUnlocks`], for the room tool.
///
/// A room type no rule mentions is always unlocked.
#[derive(Resource, Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct RoomUnlocks {
    /// Every room type in `rooms.ron` that can be designated now.
    pub unlocked: BTreeSet<String>,
    /// Every one that cannot, and what it needs.
    pub locked: BTreeMap<String, RoomLock>,
}

impl RoomUnlocks {
    pub fn is_unlocked(&self, room: &str) -> bool {
        !self.locked.contains_key(room)
    }

    pub fn lock(&self, room: &str) -> Option<&RoomLock> {
        self.locked.get(room)
    }
}

// ---------------------------------------------------------------------------
// State

/// How much the port spends on research. Port-wide.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub enum Funding {
    /// No points, no cost.
    Off,
    Low,
    #[default]
    Normal,
    High,
}

impl Funding {
    pub const ALL: [Funding; 4] = [Funding::Off, Funding::Low, Funding::Normal, Funding::High];

    pub fn label(self) -> &'static str {
        match self {
            Funding::Off => "Off",
            Funding::Low => "Low",
            Funding::Normal => "Normal",
            Funding::High => "High",
        }
    }
}

/// Whether a project can be researched.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProjectStatus {
    Completed,
    /// Can be made active or queued.
    Available,
    /// The port must reach this class first.
    NeedsClass(ClassRank),
    /// These projects must be completed first, by id.
    NeedsPrerequisites(Vec<String>),
    /// Not in the game yet: "coming later". Cannot be researched.
    Planned,
}

/// The research lab. A replicated resource owned by the server, refreshed
/// about once a second of game time and whenever something changes.
#[derive(Resource, Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ResearchState {
    pub funding: Funding,
    /// The last funding payment failed: no points until one goes through.
    pub unpaid: bool,
    /// Working research benches.
    pub benches: u32,
    /// Points made but not yet put into a project: banked while nothing is
    /// active, and spent on the next project chosen.
    pub points: f32,
    /// Points per game day at the current funding and benches.
    pub points_per_day: f32,
    /// What the current funding costs per game day. Charged hourly, and
    /// only while there is a bench.
    pub cost_per_day: Money,
    /// The project points go to, by id.
    pub active: Option<String>,
    /// Projects to start after the active one, in order, by id.
    pub queue: Vec<String>,
    /// Completed projects, in the order they were completed.
    pub completed: Vec<String>,
    /// Points put into projects not yet completed, by id. A project put
    /// aside keeps its progress.
    pub progress: BTreeMap<String, f32>,
    /// Every project in `research.ron`, by id.
    pub status: BTreeMap<String, ProjectStatus>,
}

impl ResearchState {
    pub fn is_completed(&self, project: &str) -> bool {
        self.completed.iter().any(|id| id == project)
    }

    pub fn progress_of(&self, project: &str) -> f32 {
        self.progress.get(project).copied().unwrap_or(0.0)
    }

    pub fn status_of(&self, project: &str) -> Option<&ProjectStatus> {
        self.status.get(project)
    }

    /// The active project, its points so far and its cost.
    pub fn active_progress<'a>(&'a self, defs: &'a ResearchDefs) -> Option<(&'a ProjectDef, f32)> {
        let def = defs.project(self.active.as_deref()?)?;
        Some((def, self.progress_of(&def.id)))
    }
}

/// A client's request about research. The server validates it and applies
/// it or answers with [`crate::feedback::CommandRejected`].
///
/// Registered as a replicon client message by the `research` crate.
#[derive(Message, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum ResearchCommand {
    /// Set the port's research funding.
    SetFunding(Funding),
    /// Make a project active now. It must be available. One that was active
    /// goes back to the front of the queue, keeping its progress; the new one
    /// leaves the queue if it was in it.
    ///
    /// `None` drops the active project, keeping its progress, with any queued
    /// project that needed it. Whenever nothing is active, the first
    /// available project in the queue starts; to stop research altogether,
    /// set funding to `Off`.
    SetActive(Option<String>),
    /// Add a project to the end of the queue. It must not be planned,
    /// completed, above the port's class, or already active or queued, and
    /// each of its prerequisites must be completed, active or earlier in
    /// the queue.
    Enqueue(String),
    /// Take a project out of the queue, with any queued project that needs it.
    Dequeue(String),
    /// Move a queued project to `index` in the queue. Refused if that puts it
    /// before one of its prerequisites.
    MoveInQueue { project: String, index: usize },
    /// Empty the queue. The active project carries on.
    ClearQueue,
}

/// Sent to every client when a project is completed, for the client to
/// celebrate. The new state is already in [`ResearchState`].
///
/// Registered as a replicon server message by the `research` crate.
#[derive(Message, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ResearchCompleted {
    pub project: String,
    /// Display name of the project.
    pub name: String,
}

// ---------------------------------------------------------------------------
// Money

/// Why money is asked for, for the ledger.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MoneyReason {
    /// Research funding, charged hourly.
    ResearchFunding,
    /// The cash grant for reaching a port class.
    ClassGrant(ClassRank),
    /// The reward for a step of the guide (`protocol::guide`). Booked under
    /// `rewards`.
    GuideReward,
}

/// Which way the money goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MoneyDirection {
    /// Out of the wallet. Refused if the wallet cannot cover it.
    Charge,
    /// Into the wallet. Always paid.
    Grant,
}

/// What became of a [`MoneyRequest`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MoneyOutcome {
    /// Nobody handled it.
    #[default]
    Unhandled,
    /// The wallet moved and the ledger recorded it.
    Paid,
    /// The wallet could not cover the charge. Nothing moved.
    CannotAfford,
}

/// Server only: asks for money to move into or out of the port's wallet,
/// recorded in the ledger under `reason`. Triggered with
/// `World::trigger_ref`, like `build::BuildRequest`; the economy observes
/// it, moves the money and books it, and answers in `outcome`.
///
/// For the `economy` crate: observe it, and for a `Charge` the wallet can
/// cover, take `amount` and book it; for a `Grant`, add it and book it;
/// then call [`MoneyRequest::pay`], or [`MoneyRequest::refuse`] when a
/// charge cannot be covered.
#[derive(Event, Clone, Debug, PartialEq)]
pub struct MoneyRequest {
    /// Always positive; `direction` says which way.
    pub amount: Money,
    pub direction: MoneyDirection,
    pub reason: MoneyReason,
    outcome: MoneyOutcome,
}

impl MoneyRequest {
    pub fn charge(amount: Money, reason: MoneyReason) -> Self {
        Self {
            amount,
            direction: MoneyDirection::Charge,
            reason,
            outcome: MoneyOutcome::Unhandled,
        }
    }

    pub fn grant(amount: Money, reason: MoneyReason) -> Self {
        Self {
            amount,
            direction: MoneyDirection::Grant,
            reason,
            outcome: MoneyOutcome::Unhandled,
        }
    }

    /// The money moved and was booked.
    pub fn pay(&mut self) {
        self.outcome = MoneyOutcome::Paid;
    }

    /// The wallet could not cover the charge.
    pub fn refuse(&mut self) {
        self.outcome = MoneyOutcome::CannotAfford;
    }

    pub fn outcome(&self) -> MoneyOutcome {
        self.outcome
    }

    /// How much the wallet moves if it is paid: negative for a charge.
    pub fn delta(&self) -> Money {
        match self.direction {
            MoneyDirection::Charge => -self.amount,
            MoneyDirection::Grant => self.amount,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modifiers_default_by_kind() {
        let mut modifiers = Modifiers::default();
        assert_eq!(modifiers.get(Factor::FuelFlowRate), 1.0);
        assert_eq!(modifiers.get(Bonus::Reputation), 0.0);
        modifiers.apply(&Effect::Factor(Factor::FuelFlowRate, 1.5));
        modifiers.apply(&Effect::Factor(Factor::FuelFlowRate, 2.0));
        modifiers.apply(&Effect::Bonus(Bonus::Reputation, 3.0));
        modifiers.apply(&Effect::Bonus(Bonus::Reputation, 2.0));
        modifiers.apply(&Effect::Unlock("x".into()));
        assert_eq!(modifiers.get(Factor::FuelFlowRate), 3.0);
        assert_eq!(modifiers.get(Bonus::Reputation), 5.0);
        assert_eq!(modifiers.get(Factor::WearRate), 1.0);
    }

    #[test]
    fn money_requests_answer() {
        let mut charge = MoneyRequest::charge(Money::credits(5), MoneyReason::ResearchFunding);
        assert_eq!(charge.outcome(), MoneyOutcome::Unhandled);
        assert_eq!(charge.delta(), Money::credits(-5));
        charge.refuse();
        assert_eq!(charge.outcome(), MoneyOutcome::CannotAfford);
        let grant = MoneyRequest::grant(Money::credits(5), MoneyReason::ClassGrant(ClassRank(1)));
        assert_eq!(grant.delta(), Money::credits(5));
    }
}
