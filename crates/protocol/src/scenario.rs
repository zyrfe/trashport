//! Shared types for the `scenario` crate. Starting scenarios: what a new game begins with (an empty lot, or an inherited station with problems), built from data when the world is created.
//!
//! A scenario is a [`ScenarioDef`] in `assets/data/scenarios.ron`: things to
//! build ([`ScenarioBuild`]), the state to leave them in
//! ([`StartCondition`]), and the starting wallet. The server applies the
//! chosen one once, before the first tick, through the same validated
//! planning a player's build commands use, so a scenario can never hold
//! anything a player could not build. It issues the commands itself, so
//! costs and research locks do not apply.
//!
//! Every position in a scenario is in tiles relative to its **anchor**: the
//! site's `start_focus`, rounded down. The same scenario therefore lands
//! where the cameras first look on any map big enough for it. A later
//! scenario with one plot per player would anchor each copy on its plot.
//!
//! Clients learn which scenario the game began with from the replicated
//! [`ScenarioInfo`], and show its introduction once.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::coords::Level;
use crate::economy::Money;
use crate::jobs::StaffRole;

/// The scenario a bare simulation app starts with: today's empty lot.
pub const EMPTY: &str = "empty";

/// The run-down gas station a new player inherits.
pub const INHERITED_STATION: &str = "inherited_station";

// ---------------------------------------------------------------------------
// Data: `assets/data/scenarios.ron`

/// `assets/data/scenarios.ron`: every starting scenario.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ScenarioDefs {
    pub scenarios: Vec<ScenarioDef>,
}

impl ScenarioDefs {
    pub fn get(&self, id: &str) -> Option<&ScenarioDef> {
        self.scenarios.iter().find(|s| s.id == id)
    }
}

/// One starting scenario.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScenarioDef {
    /// Stable id, chosen when a game is created.
    pub id: String,
    /// Display name: "The Inheritance".
    pub name: String,
    /// Two or three sentences the client shows once at the start, in the
    /// game's voice: who the player is and what they have.
    pub intro: String,
    /// Built in order, through the build rules. A step that cannot be built
    /// stops the game from starting, naming the step.
    #[serde(default)]
    pub build: Vec<ScenarioBuild>,
    /// Applied in order once everything is built.
    #[serde(default)]
    pub conditions: Vec<StartCondition>,
    /// The wallet's balance at the start, if not the economy's default.
    #[serde(default)]
    pub wallet: Option<Money>,
}

/// A tile, relative to the scenario's anchor, `(x, z)`.
pub type Offset = (i32, i32);

/// One thing a scenario builds. Positions are relative to the anchor.
///
/// In RON: `Floor(floor: "concrete", from: (-6, -6), to: (-2, -2))`,
/// `Walls(wall: "corrugated", from: (-6, -6), to: (-1, -6))`,
/// `Object(object: "fuel_pump", at: (17, -7), turns: 3)`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ScenarioBuild {
    /// Lays `floor` (an id in `floors.ron`) on every tile from `from` to
    /// `to`, both corners included.
    Floor {
        floor: String,
        from: Offset,
        to: Offset,
        #[serde(default)]
        level: Level,
    },
    /// A straight run of `wall` (an id in `walls.ron`) between two grid
    /// corners. Corner `(x, z)` is the north-west corner of tile `(x, z)`.
    Walls {
        wall: String,
        from: Offset,
        to: Offset,
        #[serde(default)]
        level: Level,
    },
    /// One object (an id in `objects.ron`), the minimum corner of its
    /// turned footprint at `at`, turned `turns` quarter turns as the
    /// placement tool turns it.
    Object {
        object: String,
        at: Offset,
        #[serde(default)]
        turns: u8,
        #[serde(default)]
        level: Level,
    },
    /// Designates every tile from `from` to `to`, both corners included,
    /// as a room of type `room` (an id in `rooms.ron`), through the same
    /// rules as `RoomCommand::Designate`. Every tile needs floor. Named
    /// `name`, or from the type's names when left out.
    Room {
        room: String,
        from: Offset,
        to: Offset,
        #[serde(default)]
        level: Level,
        #[serde(default)]
        name: Option<String>,
    },
}

/// The state a scenario leaves things in. Objects are named by any tile
/// they cover, relative to the anchor, as `EconomyCommand` names them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum StartCondition {
    /// The stock slot of `good` at the object covering `at`. Each part left
    /// out stays as a new object has it: empty, at the good's default
    /// price, with auto-restock on.
    Stock {
        at: Offset,
        #[serde(default)]
        level: Level,
        /// Good id in `goods.ron`.
        good: String,
        /// Units on the shelf, at most its capacity.
        #[serde(default)]
        units: Option<u32>,
        /// The price as a multiple of the good's fair price: 2.0 is double.
        #[serde(default)]
        price: Option<f32>,
        #[serde(default)]
        auto_restock: Option<bool>,
    },
    /// Grime painted on every tile from `from` to `to`: `amount`, give or
    /// take up to `vary`, which varies by position the same way every time.
    Grime {
        from: Offset,
        to: Offset,
        #[serde(default)]
        level: Level,
        amount: u8,
        #[serde(default)]
        vary: u8,
    },
    /// Litter scattered from `from` to `to`: `pieces` on about one tile in
    /// `every`, picked by position the same way every time.
    Litter {
        from: Offset,
        to: Offset,
        #[serde(default)]
        level: Level,
        pieces: u8,
        #[serde(default = "one")]
        every: u8,
    },
    /// The bin covering `at` holds `fill` pieces, at most its capacity.
    BinFill {
        at: Offset,
        #[serde(default)]
        level: Level,
        fill: u8,
    },
    /// The object covering `at` is this worn, 0 to 100
    /// (`protocol::wear::MAX_WEAR`).
    Wear {
        at: Offset,
        #[serde(default)]
        level: Level,
        wear: u8,
    },
    /// The object covering `at` is out of order, for `reason`: a predicate
    /// that follows its name, as in `breakdowns.ron`. A technician mends it.
    Broken {
        at: Offset,
        #[serde(default)]
        level: Level,
        reason: String,
    },
    /// A nest of `pest` (an id in `pests.ron`) on the tile `at`.
    Nest {
        at: Offset,
        #[serde(default)]
        level: Level,
        pest: String,
        population: u16,
        #[serde(default)]
        discovered: bool,
    },
    /// Staff already on the payroll. No hiring fee is charged.
    Staff { role: StaffRole, count: u32 },
    /// Research points banked, for the first project chosen.
    ResearchPoints(f32),
    /// The landing fee.
    LandingFee(Money),
    /// The sign on the door: `Open(false)` starts the port closed, so no
    /// ship comes until the player turns it.
    Open(bool),
}

fn one() -> u8 {
    1
}

impl StartCondition {
    /// A short name for error messages.
    pub fn label(&self) -> &'static str {
        match self {
            StartCondition::Stock { .. } => "Stock",
            StartCondition::Grime { .. } => "Grime",
            StartCondition::Litter { .. } => "Litter",
            StartCondition::BinFill { .. } => "BinFill",
            StartCondition::Wear { .. } => "Wear",
            StartCondition::Broken { .. } => "Broken",
            StartCondition::Nest { .. } => "Nest",
            StartCondition::Staff { .. } => "Staff",
            StartCondition::ResearchPoints(_) => "ResearchPoints",
            StartCondition::LandingFee(_) => "LandingFee",
            StartCondition::Open(_) => "Open",
        }
    }
}

// ---------------------------------------------------------------------------
// Replicated

/// The scenario the game began with. A replicated resource owned by the
/// server, spawned when the world is created.
///
/// The client shows `intro` once, at the start. `applied` is the marker
/// that the scenario's set-up has been done: the server never applies a
/// scenario to a game that has one with `applied` set, so a client joining
/// later, or a loaded save, gets the world as it is.
#[derive(Resource, Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ScenarioInfo {
    /// Scenario id in `scenarios.ron`.
    pub id: String,
    /// Display name.
    pub name: String,
    /// The introduction, two or three sentences.
    pub intro: String,
    /// The set-up has been applied. Always true once the game is running.
    pub applied: bool,
}
