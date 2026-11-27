//! Shared types for the `profile` crate. The port's profile: reputation, class (gas station up to full-service spaceport), and the objectives that raise it.
//!
//! - **Reputation**, 0 to 100, is how well the port treats visitors. It
//!   drifts slowly toward a target made of named, weighted
//!   [`ReputationTerm`]s, one per signal, so the UI can show why it is what
//!   it is.
//! - **Appeal** is how many ships notice the port: the sum of what installed
//!   objects add, with diminishing returns per kind of object.
//! - **Class** is the port's rank, in the order of `assets/data/port_classes.ron`.
//!   Each class lists [`Objective`]s to reach it and [`ClassRewards`] for
//!   reaching it. A port is promoted one class at a time and never demoted.
//!
//! The `profile` crate registers these with replicon and owns the rules.
//! Other crates read [`PortProfile`]: ship traffic uses
//! [`PortProfile::traffic_tier`] (which ship classes come) and
//! [`PortProfile::traffic_multiplier`] (how often).

use std::collections::BTreeMap;
use std::fmt;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::economy::Money;

/// A port class: its position in `port_classes.ron`, starting at 0 for the
/// class a new game starts in.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub struct ClassRank(pub u8);

impl ClassRank {
    /// The class a new game starts in.
    pub const FIRST: ClassRank = ClassRank(0);

    pub fn next(self) -> ClassRank {
        ClassRank(self.0.saturating_add(1))
    }

    pub fn index(self) -> usize {
        self.0 as usize
    }
}

impl fmt::Display for ClassRank {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "class {}", self.0 + 1)
    }
}

// ---------------------------------------------------------------------------
// Data: `assets/data/port_classes.ron`

/// `assets/data/port_classes.ron`: the classes in order, and what installed
/// objects add to appeal.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProfileDefs {
    /// From a new game's class to the last. The first class's objectives are
    /// ignored; its rewards apply from the start.
    pub classes: Vec<PortClassDef>,
    /// Appeal of one installed object, by object id in `objects.ron`.
    /// Objects not listed add none.
    #[serde(default)]
    pub appeal: BTreeMap<String, f32>,
    /// Each further object of the same kind adds this fraction of what the
    /// one before it added, so `n` of a kind add
    /// `appeal * (1 - falloff^n) / (1 - falloff)`.
    #[serde(default = "default_appeal_falloff")]
    pub appeal_falloff: f32,
}

fn default_appeal_falloff() -> f32 {
    0.6
}

impl Default for ProfileDefs {
    fn default() -> Self {
        Self {
            classes: Vec::new(),
            appeal: BTreeMap::new(),
            appeal_falloff: default_appeal_falloff(),
        }
    }
}

impl ProfileDefs {
    pub fn class(&self, rank: ClassRank) -> Option<&PortClassDef> {
        self.classes.get(rank.index())
    }

    /// The rank of the class with this id.
    pub fn rank_of(&self, id: &str) -> Option<ClassRank> {
        self.classes
            .iter()
            .position(|class| class.id == id)
            .map(|i| ClassRank(i as u8))
    }

    /// The highest class.
    pub fn top(&self) -> ClassRank {
        ClassRank(self.classes.len().saturating_sub(1) as u8)
    }

    /// Display name of a class, or a placeholder for an unknown rank.
    pub fn class_name(&self, rank: ClassRank) -> String {
        self.class(rank)
            .map_or_else(|| rank.to_string(), |class| class.name.clone())
    }

    /// Appeal of one installed object of this id.
    pub fn appeal_of(&self, object: &str) -> f32 {
        self.appeal.get(object).copied().unwrap_or(0.0)
    }

    /// What `count` objects of one kind add together, each worth `appeal`
    /// before the falloff.
    pub fn appeal_of_many(&self, appeal: f32, count: u32) -> f32 {
        let falloff = self.appeal_falloff.clamp(0.0, 0.99);
        appeal * (1.0 - falloff.powi(count as i32)) / (1.0 - falloff)
    }
}

/// One port class in `port_classes.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PortClassDef {
    /// Stable id, used by research projects' `class` and in save files.
    pub id: String,
    /// Display name: "Truck Stop".
    pub name: String,
    /// One line of flavour for the UI.
    #[serde(default)]
    pub description: String,
    /// All must hold at the same time to be promoted into this class from
    /// the one below. Ignored for the first class.
    #[serde(default)]
    pub objectives: Vec<Objective>,
    /// Granted once, on promotion into this class. The first class's apply
    /// from the start of a game.
    pub rewards: ClassRewards,
}

/// What reaching a class gives the port. Research projects whose `class`
/// is this class also become available; see
/// `protocol::research::ResearchDefs::opened_by`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClassRewards {
    /// Paid into the wallet on promotion.
    #[serde(default)]
    pub grant: Money,
    /// Which ship classes come, for the ships crate. Higher tiers bring
    /// bigger and better ships. Starts at 1.
    pub traffic_tier: u8,
    /// How often ships come, relative to the base rate, before appeal and
    /// reputation. See [`TrafficFactors`].
    pub traffic_multiplier: f32,
    /// Objects that cannot be built until the port reaches this class (or
    /// a research project that also unlocks them is done).
    #[serde(default)]
    pub unlock_objects: Vec<String>,
    /// Room types, by id in `rooms.ron`, that cannot be designated until the
    /// port reaches this class (or a research project that also unlocks them
    /// is done).
    #[serde(default)]
    pub unlock_rooms: Vec<String>,
}

/// A condition for promotion, evaluated from data. Written in RON as, for
/// example, `ShipsServed(6)`, `Reputation(40)`,
/// `Installed(object: "neon_sign", count: 1)`, `Research("bulk_buying")` or
/// `WorkingRooms(kind: "diner", count: 1)`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Objective {
    /// Ships that left with all the fuel they wanted, since the game began
    /// (`Traffic::refuelled`).
    ShipsServed(u32),
    /// Reputation at least this, 0 to 100.
    Reputation(f32),
    /// Appeal at least this.
    Appeal(f32),
    /// At least this many landing pads built.
    LandingPads(u32),
    /// At least this many staff on the payroll.
    Staff(u32),
    /// Takings since the game began, at least this: sales revenue plus
    /// landing fees in the all-time ledger. Refunds and grants do not count.
    CashEarned(Money),
    /// At least `count` of one object built.
    Installed { object: String, count: u32 },
    /// One research project completed, by id in `research.ron`.
    Research(String),
    /// At least this many research projects completed.
    ResearchCount(u32),
    /// At least `count` rooms of one type, by id in `rooms.ron`, working:
    /// designated and meeting their whole checklist
    /// (`protocol::rooms::RoomStatus::working`).
    WorkingRooms { kind: String, count: u32 },
}

impl Objective {
    /// The number that has to be reached.
    pub fn target(&self) -> f32 {
        match self {
            Objective::ShipsServed(n)
            | Objective::LandingPads(n)
            | Objective::Staff(n)
            | Objective::ResearchCount(n)
            | Objective::Installed { count: n, .. }
            | Objective::WorkingRooms { count: n, .. } => *n as f32,
            Objective::Reputation(x) | Objective::Appeal(x) => *x,
            Objective::CashEarned(money) => money.as_credits_f64() as f32,
            Objective::Research(_) => 1.0,
        }
    }
}

/// Progress on one objective toward the next class. Replicated in
/// [`PortProfile::objectives`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ObjectiveProgress {
    pub objective: Objective,
    /// Where the port is now, in the objective's unit: ships, points,
    /// credits, or 0/1 for a research project.
    pub current: f32,
    /// [`Objective::target`].
    pub target: f32,
    pub met: bool,
}

impl ObjectiveProgress {
    /// Progress from 0 to 1, for bars.
    pub fn fraction(&self) -> f32 {
        if self.met || self.target <= 0.0 {
            1.0
        } else {
            (self.current / self.target).clamp(0.0, 1.0)
        }
    }
}

// ---------------------------------------------------------------------------
// Reputation

/// A signal reputation is built from. Each is one [`ReputationTerm`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ReputationSignal {
    /// Ships served in full against ships turned away, left short of fuel,
    /// refusing the fuel price, finding no fuel or leaving crew behind.
    /// From `Traffic`.
    ShipService,
    /// Customers' satisfied thoughts against their complaints about service:
    /// too expensive, sold out, cannot reach, nobody serving, nowhere to sit.
    /// From `PeonStatus`. Complaints about filth and broken machines are left
    /// to the `Cleanliness` and `Breakdowns` terms, which already judge the
    /// port on them, so nothing counts twice.
    CustomerMood,
    /// The cleanliness rating, when the port has one
    /// (`protocol::grime::Cleanliness`).
    Cleanliness,
    /// Objects out of order (`protocol::wear::OutOfOrder`), when objects wear.
    Breakdowns,
    /// Pest nests someone has found (`protocol::pests::Nest`), when there
    /// are pests.
    Pests,
    /// Flat bonuses from research (`protocol::research::Bonus::Reputation`).
    Research,
}

impl ReputationSignal {
    pub const ALL: [ReputationSignal; 6] = [
        ReputationSignal::ShipService,
        ReputationSignal::CustomerMood,
        ReputationSignal::Cleanliness,
        ReputationSignal::Breakdowns,
        ReputationSignal::Pests,
        ReputationSignal::Research,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ReputationSignal::ShipService => "Ship service",
            ReputationSignal::CustomerMood => "Customer mood",
            ReputationSignal::Cleanliness => "Cleanliness",
            ReputationSignal::Breakdowns => "Breakdowns",
            ReputationSignal::Pests => "Pests",
            ReputationSignal::Research => "Research",
        }
    }
}

/// One line of the reputation breakdown.
///
/// The reputation target is a base value plus every term's `points`. A term
/// whose signal does not exist in this game (no grime system, say) is not
/// `present` and counts nothing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReputationTerm {
    pub signal: ReputationSignal,
    pub present: bool,
    /// How the port is doing on this signal, -1 (awful) to 1 (great). 0 is
    /// neutral, including when there is nothing to judge yet.
    pub score: f32,
    /// The most points the term can add or take away.
    pub weight: f32,
    /// `score * weight`: what it adds to the target, negative if it takes away.
    pub points: f32,
    /// A short explanation for the UI: "7 of 9 recent ships fully refuelled".
    pub detail: String,
}

// ---------------------------------------------------------------------------
// Appeal and traffic

/// What one kind of installed object adds to appeal.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppealSource {
    /// Object id in `objects.ron`.
    pub object: String,
    pub count: u32,
    /// What they add together, after the falloff and before research.
    pub appeal: f32,
}

/// The parts of [`PortProfile::traffic_multiplier`], which is their product.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrafficFactors {
    /// The current class's [`ClassRewards::traffic_multiplier`].
    pub class: f32,
    /// More appeal, more ships notice: 1 with no appeal, rising with
    /// diminishing returns.
    pub appeal: f32,
    /// Word of mouth: below 1 for a poor reputation, above 1 for a good one.
    pub reputation: f32,
    /// `protocol::research::Factor::ShipArrivalRate`.
    pub research: f32,
}

impl Default for TrafficFactors {
    fn default() -> Self {
        Self {
            class: 1.0,
            appeal: 1.0,
            reputation: 1.0,
            research: 1.0,
        }
    }
}

impl TrafficFactors {
    pub fn product(&self) -> f32 {
        self.class * self.appeal * self.reputation * self.research
    }
}

/// The figures objectives are judged on.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PortStats {
    /// [`Objective::ShipsServed`].
    pub ships_served: u32,
    /// [`Objective::CashEarned`].
    pub cash_earned: Money,
    pub landing_pads: u32,
    pub staff: u32,
    pub research_completed: u32,
    /// Built objects by object id.
    pub objects: BTreeMap<String, u32>,
    /// Working rooms by room type id. [`Objective::WorkingRooms`].
    #[serde(default)]
    pub working_rooms: BTreeMap<String, u32>,
}

/// When the port reached a class.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClassRecord {
    pub class: ClassRank,
    /// Game day, starting at 1.
    pub day: u64,
    pub tick: u64,
}

/// The port's profile. A replicated resource owned by the server.
///
/// What other crates read: `traffic_tier` and `traffic_multiplier` for ship
/// arrivals, `class` for anything gated on it, `reputation` and `appeal`
/// for anything that should scale with them.
#[derive(Resource, Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct PortProfile {
    /// 0 to 100. Moves slowly toward `reputation_target`.
    pub reputation: f32,
    /// Where reputation is heading: a base plus every term's points, 0 to 100.
    pub reputation_target: f32,
    /// One per [`ReputationSignal`], in [`ReputationSignal::ALL`] order.
    pub reputation_terms: Vec<ReputationTerm>,
    /// Sum of [`Self::appeal_sources`], times research, plus research bonuses.
    pub appeal: f32,
    /// Per kind of installed object that has appeal, by object id.
    pub appeal_sources: Vec<AppealSource>,
    /// The current class. Never goes down.
    pub class: ClassRank,
    /// Progress toward the next class. Empty at the top class.
    pub objectives: Vec<ObjectiveProgress>,
    /// The current class's [`ClassRewards::traffic_tier`].
    pub traffic_tier: u8,
    /// How often ships should come relative to the base rate: the product
    /// of [`Self::traffic_factors`]. Research's `ShipArrivalRate` is already
    /// in it; the ships crate applies this number alone.
    pub traffic_multiplier: f32,
    pub traffic_factors: TrafficFactors,
    pub stats: PortStats,
    /// Every class reached, the first one included, in order.
    pub history: Vec<ClassRecord>,
}

impl PortProfile {
    /// The class above the current one, if there is one.
    pub fn next_class(&self, defs: &ProfileDefs) -> Option<ClassRank> {
        let next = self.class.next();
        defs.class(next).map(|_| next)
    }

    /// Objectives met toward the next class, and how many there are.
    pub fn objectives_met(&self) -> (usize, usize) {
        (
            self.objectives.iter().filter(|o| o.met).count(),
            self.objectives.len(),
        )
    }

    pub fn term(&self, signal: ReputationSignal) -> Option<&ReputationTerm> {
        self.reputation_terms.iter().find(|t| t.signal == signal)
    }
}

/// Sent to every client when the port is promoted, for the client to
/// celebrate. The new state is already in [`PortProfile`].
///
/// Registered as a replicon server message by the `profile` crate.
#[derive(Message, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ClassReached {
    pub class: ClassRank,
    /// Display name of the new class.
    pub name: String,
    /// Paid into the wallet with it.
    pub grant: Money,
    pub traffic_tier: u8,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appeal_falls_off_per_kind() {
        let defs = ProfileDefs {
            appeal_falloff: 0.5,
            ..default()
        };
        assert_eq!(defs.appeal_of_many(4.0, 0), 0.0);
        assert_eq!(defs.appeal_of_many(4.0, 1), 4.0);
        assert_eq!(defs.appeal_of_many(4.0, 2), 6.0);
        assert!((defs.appeal_of_many(4.0, 50) - 8.0).abs() < 1e-4);
    }

    #[test]
    fn objective_progress_fraction() {
        let progress = ObjectiveProgress {
            objective: Objective::ShipsServed(10),
            current: 4.0,
            target: 10.0,
            met: false,
        };
        assert!((progress.fraction() - 0.4).abs() < 1e-6);
        assert_eq!(Objective::CashEarned(Money::credits(1500)).target(), 1500.0);
    }
}
