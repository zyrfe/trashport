//! Shared types for the `pests` crate. Pests and infestations: nests that grow on grime and litter, what they damage, and how they are cleared.
//!
//! Pests are nest populations, not one entity per bug. The server simulates
//! each [`Nest`] as a number; clients draw the nest and a handful of
//! critters from [`Nest::population`]. Every pest type is a [`PestDef`] in
//! `assets/data/pests.ron`, and how it arrives, what it eats and what it
//! damages are behaviours chosen by data ([`PestArrival`], [`PestFood`],
//! [`PestDamage`]). The `pests` crate registers these with replicon and owns
//! the rules.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::coords::TilePos;
use crate::defs::AssetCategory;
use crate::economy::{GoodKind, Money};

/// A nest of pests on one tile. Spawned by the server with `Replicated`;
/// despawned when it dies out or is cleared.
///
/// `population` only changes when the whole number does, so it replicates
/// rarely. A nest is sent to clients only once it is `discovered`: until
/// then the `pests` crate hides it with a replicon visibility filter, so a
/// client never holds an undiscovered nest at all.
#[derive(Component, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Nest {
    /// Pest id in `pests.ron`.
    pub pest: String,
    /// The tile the nest sits on.
    pub tile: TilePos,
    /// Critters living in it.
    pub population: u16,
    /// Someone has seen it. Only discovered nests post jobs to clear them,
    /// count against a room's cleanliness, or reach clients. Always true
    /// on a client.
    pub discovered: bool,
}

/// Pests across the port, for the HUD. A replicated resource owned by the
/// server.
#[derive(Resource, Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct PestReport {
    /// Nests now, discovered or not.
    pub nests: u32,
    /// Nests someone has seen.
    pub discovered: u32,
    /// Critters in every nest.
    pub population: u32,
    /// Critters in discovered nests: what the player can know about.
    pub known_population: u32,
    /// The game day `*_today` counts cover, starting at 1.
    pub day: u64,
    /// Units of stock eaten off shelves since the day began.
    pub stock_eaten_today: u32,
    /// What the eaten units cost at wholesale since the day began.
    pub value_eaten_today: Money,
    pub stock_eaten_yesterday: u32,
    pub value_eaten_yesterday: Money,
    pub stock_eaten_all_time: u32,
    pub value_eaten_all_time: Money,
    /// Nests cleared by staff, all time.
    pub nests_cleared: u32,
}

/// Pests ate stock off a shelf. Written on the server by the `pests` crate
/// after it has taken the units out of the object's `Stock`, for anything
/// that wants to book or show the loss.
#[derive(Message, Clone, Debug, PartialEq, Eq)]
pub struct StockEaten {
    pub nest: Entity,
    /// The object whose `Stock` lost the units.
    pub object: Entity,
    /// Good id in `goods.ron`.
    pub good: String,
    pub units: u32,
}

/// An entry in `pests.ron`: one type of pest.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PestDef {
    /// Stable id, used in [`Nest::pest`] and save files.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Model id of one critter under `assets/models/characters/`.
    pub model: String,
    /// Model id of the nest under `assets/models/props/`.
    #[serde(default = "default_nest_model")]
    pub nest_model: String,
    /// Flavour text for the UI.
    #[serde(default)]
    pub description: String,
    /// What feeds the nest.
    pub food: PestFood,
    /// How new nests appear.
    pub arrival: PestArrival,
    /// How the population follows its food.
    pub growth: PestGrowth,
    /// How a big nest seeds another nearby.
    pub spread: PestSpread,
    /// What a nest does to the port, every one of these at once.
    #[serde(default)]
    pub damage: Vec<PestDamage>,
    /// When a nest is seen.
    pub discovery: PestDiscovery,
    /// Clearing jobs, survivors and traps.
    pub control: PestControl,
}

fn default_nest_model() -> String {
    "pest_nest".into()
}

impl PestDef {
    /// Path of the critter's exported model, relative to the assets folder.
    pub fn model_path(&self) -> String {
        format!(
            "models/{}/{}.glb",
            AssetCategory::Characters.dir(),
            self.model
        )
    }

    /// Path of the critter model's sidecar, relative to the assets folder.
    pub fn meta_path(&self) -> String {
        format!(
            "models/{}/{}.meta.ron",
            AssetCategory::Characters.dir(),
            self.model
        )
    }

    /// Path of the nest's exported model, relative to the assets folder.
    pub fn nest_model_path(&self) -> String {
        format!(
            "models/{}/{}.glb",
            AssetCategory::Props.dir(),
            self.nest_model
        )
    }

    /// How far from its nest a pest finds food, in tiles.
    pub fn food_radius(&self) -> i32 {
        match &self.food {
            PestFood::Scavenger { radius, .. } => *radius,
        }
    }

    /// The kinds of goods it eats off shelves.
    pub fn eats(&self) -> &[GoodKind] {
        match &self.food {
            PestFood::Scavenger { eats, .. } => eats,
        }
    }

    /// How much richer its food is inside a room that holds food.
    pub fn food_room(&self) -> f32 {
        match &self.food {
            PestFood::Scavenger { food_room, .. } => *food_room,
        }
    }
}

/// What feeds a nest. Food is measured in critters' worth: a nest grows
/// towards `food / growth.food_per_critter` critters.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PestFood {
    /// Eats the mess within `radius` tiles of its nest: `grime` food for
    /// each point of grime above `grime_floor` on a tile, `litter` for each
    /// piece of litter, up to `bin` for each bin filled beyond
    /// `bin_overfull` of its capacity (all of it for a full bin), and
    /// `stock` for each unit of the kinds in `eats` on a nearby shelf, up to
    /// `stock_cap` food per shelf.
    ///
    /// Mess, bins and shelves inside a room that holds food (a diner or
    /// snack bar, a shop with stock, or any room with shelves of what it
    /// eats) count `food_room` times over: scraps of meals are richer than
    /// dust.
    Scavenger {
        radius: i32,
        grime: f32,
        /// Grime up to this on a tile is not food.
        #[serde(default)]
        grime_floor: u8,
        litter: f32,
        /// Fraction of a bin's capacity above which its fill is food.
        bin_overfull: f32,
        bin: f32,
        stock: f32,
        stock_cap: f32,
        /// Goods of these kinds are food. Empty means none.
        #[serde(default)]
        eats: Vec<GoodKind>,
        /// How much richer food is inside a room that holds food. 1 (the
        /// default) makes such rooms no different.
        #[serde(default = "one_f32")]
        food_room: f32,
    },
}

fn one_f32() -> f32 {
    1.0
}

/// How new nests of a pest appear.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PestArrival {
    /// Breeds out of the mess. Where at least `food` has been within reach
    /// for `hours` game hours in a row, a nest appears with chance
    /// `chance_per_hour` every hour after, on a sheltered tile nearby, with
    /// `population` critters.
    Breeds {
        food: f32,
        hours: f32,
        chance_per_hour: f32,
        population: u16,
    },
}

/// How a nest's population follows its food.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PestGrowth {
    /// Food that supports one critter.
    pub food_per_critter: f32,
    /// Growth rate per game day while there is food to spare: logistic,
    /// so a small nest grows by about this fraction of itself per day and
    /// slows as it nears what its food supports.
    pub per_day: f32,
    /// Fraction of the critters beyond what the food supports that die off
    /// per game day.
    pub starve_per_day: f32,
    /// No nest holds more than this.
    pub max_population: u16,
}

/// How a big nest seeds another.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PestSpread {
    /// A nest this big may seed another.
    pub population: u16,
    /// Chance per game hour that it does.
    pub chance_per_hour: f32,
    /// The new nest is within this many tiles.
    pub radius: i32,
    /// No two nests closer than this many tiles.
    pub spacing: i32,
    /// Fraction of the parent's critters that move to the new nest.
    pub share: f32,
}

/// One kind of harm a nest does.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PestDamage {
    /// Eats stock of the kinds its food lists ([`PestDef::eats`]) off
    /// shelves within `reach` tiles: `per_critter_per_day` units for each
    /// critter.
    EatsStock {
        reach: i32,
        per_critter_per_day: f32,
    },
    /// Fouls the tiles within `radius` of the nest with grime.
    Fouls {
        radius: i32,
        grime_per_critter_per_day: f32,
    },
    /// Chews the cables of objects within `reach` tiles: wear points per
    /// critter per day, shared among them.
    Chews {
        reach: i32,
        wear_per_critter_per_day: f32,
    },
}

/// When a nest is seen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PestDiscovery {
    /// Anyone walking within this many metres of a nest sees it.
    pub radius: f32,
    /// A nest this big is noticed by everyone.
    pub population: u16,
}

/// Clearing nests and holding them down.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PestControl {
    /// Work in a `ClearNest` job.
    pub clear_work: u32,
    /// When a nest is cleared and the food that fed it is still there, the
    /// chance that survivors start a new one nearby.
    pub reseed_chance: f32,
    /// Fraction of the cleared nest's critters that survive to re-seed.
    pub survivors: f32,
    /// What a `pest_trap` does to this pest.
    pub trap: TrapEffect,
}

/// What a pest trap does to nests of one pest within its radius.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrapEffect {
    /// Reach in tiles from the trap.
    pub radius: i32,
    /// Growth is multiplied by this.
    pub growth: f32,
    /// Critters caught per trap per game day.
    pub catch_per_day: f32,
    /// Chance of a new nest arriving near a trap is multiplied by this.
    pub arrival: f32,
}
