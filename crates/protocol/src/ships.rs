//! Shared types for the `ships` crate: ship definitions, the replicated ship
//! component and traffic statistics.
//!
//! The `ships` crate registers these with replicon and owns the rules.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::defs::AssetCategory;
use crate::economy::Money;

/// An entry in `ships.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShipDef {
    /// Stable id, used in [`Ship::def`] and save files.
    pub id: String,
    /// Display name of the class, such as "Small Shuttle".
    pub name: String,
    /// Model id under `assets/models/ships/`.
    pub model: String,
    /// Crew aboard, inclusive range.
    pub crew: (u8, u8),
    /// Litres of fuel wanted, inclusive range.
    pub fuel_wanted: (u32, u32),
    /// The most the captain will pay per litre, inclusive range. Each ship
    /// draws its own limit from it.
    pub max_fuel_price: (Money, Money),
    /// Relative frequency among ship classes. 0 never comes.
    pub frequency: f32,
    /// Callsign prefixes; a number is added. A built-in list when empty.
    #[serde(default)]
    pub callsigns: Vec<String>,
    /// Passengers aboard, inclusive range. They go ashore when the ship
    /// docks and spend their layover in the port. `(0, 0)` for crew only.
    #[serde(default)]
    pub passengers: (u8, u8),
    /// How long the ship plans to stay docked, in game minutes. Its crew and
    /// passengers are called back when it ends, and it leaves once everyone
    /// is aboard. 0 for a refuelling stop: called back after the longest
    /// stay, and gone as soon as it is fuelled and everyone is back.
    #[serde(default)]
    pub layover_minutes: u32,
    /// The lowest traffic tier (`protocol::profile::PortProfile::traffic_tier`)
    /// at which this class comes. 1 comes to a new gas station.
    #[serde(default = "first_tier")]
    pub min_tier: u8,
}

fn first_tier() -> u8 {
    1
}

impl ShipDef {
    /// The layover in simulation ticks: [`ShipDef::layover_minutes`] of
    /// game time. A ship with a layover docked at tick `t` calls its crew
    /// and passengers back at `t + layover_ticks()`.
    pub fn layover_ticks(&self) -> u64 {
        self.layover_minutes as u64 * crate::clock::TICKS_PER_DAY / (24 * 60)
    }

    /// Whether this class comes to a port at traffic tier `tier`.
    pub fn comes_at(&self, tier: u8) -> bool {
        self.min_tier <= tier
    }

    /// Path of the exported model, relative to the assets folder.
    pub fn model_path(&self) -> String {
        format!("models/{}/{}.glb", AssetCategory::Ships.dir(), self.model)
    }

    /// Path of the asset pipeline's sidecar, relative to the assets folder.
    pub fn meta_path(&self) -> String {
        format!(
            "models/{}/{}.meta.ron",
            AssetCategory::Ships.dir(),
            self.model
        )
    }
}

/// Where a ship is in its visit.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub enum ShipPhase {
    /// On approach, not yet visible over the pad. The pad is reserved.
    #[default]
    Inbound,
    /// Descending onto the pad.
    Landing,
    /// On the pad: fuelling, crew ashore.
    Docked,
    /// Lifting off. Despawned when the phase ends.
    Departing,
}

impl ShipPhase {
    pub fn label(self) -> &'static str {
        match self {
            ShipPhase::Inbound => "Inbound",
            ShipPhase::Landing => "Landing",
            ShipPhase::Docked => "Docked",
            ShipPhase::Departing => "Departing",
        }
    }
}

/// How the visit is going, for the UI. Mostly about fuel.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub enum ShipMood {
    /// Not docked yet.
    #[default]
    Arriving,
    /// Taking on fuel.
    Fuelling,
    /// Got all the fuel it wanted.
    Served,
    /// Got some fuel before the tanks ran dry.
    ShortOfFuel,
    /// The fuel price was above the captain's limit, so it bought none.
    FuelTooExpensive,
    /// No pump reaches the pad, or no tank has fuel.
    NoFuel,
    /// Docked and wanting no fuel.
    JustVisiting,
}

impl ShipMood {
    pub fn label(self) -> &'static str {
        match self {
            ShipMood::Arriving => "Arriving",
            ShipMood::Fuelling => "Fuelling",
            ShipMood::Served => "Refuelled",
            ShipMood::ShortOfFuel => "Short of fuel",
            ShipMood::FuelTooExpensive => "Fuel too expensive",
            ShipMood::NoFuel => "No fuel available",
            ShipMood::JustVisiting => "Just visiting",
        }
    }
}

/// A ship visiting the port. Spawned by the server with `Replicated` when
/// it is scheduled, despawned when it has left.
///
/// The ship sits at `berth` facing `yaw` the whole visit. Clients animate
/// the descent over `Landing` and the ascent over `Departing` from
/// `phase_started` and `phase_ends`, so the server sends nothing per tick.
#[derive(Component, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Ship {
    /// Ship definition id in `ships.ron`.
    pub def: String,
    /// Display name, such as "GRUB-417".
    pub callsign: String,
    pub phase: ShipPhase,
    /// Game tick the current phase began.
    pub phase_started: u64,
    /// Game tick the current phase ends. While `Docked` this is the latest
    /// the ship will leave; it usually leaves earlier.
    pub phase_ends: u64,
    /// The landing pad it is assigned to.
    #[entities]
    #[serde(with = "crate::entity_serde")]
    pub pad: Entity,
    /// Where the ship's origin rests on the pad, in Bevy space.
    pub berth: Vec3,
    /// The ship's facing about +Y, in radians. 0 faces +Z.
    pub yaw: f32,
    /// Litres the captain wants.
    pub fuel_wanted: u32,
    /// Litres pumped so far.
    pub fuel_loaded: u32,
    pub crew_total: u8,
    /// Crew currently off the ship.
    pub crew_ashore: u8,
    /// Passengers aboard on arrival, drawn from [`ShipDef::passengers`].
    pub passengers_total: u8,
    /// Passengers off the ship, used like `crew_ashore`: once docked, the
    /// ships crate sends them down the ramp in small groups
    /// (`peons::SpawnPassengers`) and adds each group here; the peons crate
    /// reports each one back aboard (`peons::PassengerBoarded`) and it is
    /// taken off. The ship does not leave while any are ashore, until the
    /// hard limit, as for crew: they are called back with
    /// `peons::RecallCrew`, and any still ashore when it leaves are left
    /// behind with `peons::ShipLeaving`.
    pub passengers_ashore: u8,
    pub mood: ShipMood,
    /// The captain has called the crew and passengers back because the stay
    /// ran long or the layover is over.
    pub recalled: bool,
    /// The landing fee charged on docking.
    pub fee_paid: Money,
}

impl Ship {
    /// Progress through the current phase, 0 to 1, at `tick`.
    pub fn phase_progress(&self, tick: f64) -> f32 {
        let span = self.phase_ends.saturating_sub(self.phase_started).max(1) as f64;
        ((tick - self.phase_started as f64) / span).clamp(0.0, 1.0) as f32
    }
}

/// Ship traffic since the game started. A replicated resource owned by the
/// server.
#[derive(Resource, Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Traffic {
    /// Ships that touched down.
    pub landed: u32,
    /// Ships that found every pad taken, circled until none came free, and
    /// went elsewhere. A sign the port is over capacity.
    pub turned_away: u32,
    /// Ships that found every pad taken and circled until one came free.
    #[serde(default)]
    pub held: u32,
    /// Ships circling now, waiting for a pad. While one circles no other
    /// ship is due.
    #[serde(default)]
    pub circling: u32,
    /// Passengers who came ashore.
    #[serde(default)]
    pub passengers: u32,
    /// Passengers still ashore when their ship left without them.
    #[serde(default)]
    pub passengers_left_behind: u32,
    /// Ships that lifted off and left.
    pub departed: u32,
    /// Ships that got all the fuel they wanted.
    pub refuelled: u32,
    /// Ships that got some fuel but not all.
    pub short_of_fuel: u32,
    /// Ships that refused the fuel price.
    pub fuel_too_expensive: u32,
    /// Ships that wanted fuel and found none.
    pub no_fuel: u32,
    /// Litres sold to ships.
    pub litres_sold: u64,
    /// Ships that had to recall their crew after the longest stay.
    pub recalled: u32,
    /// Crew members still ashore when their ship left without them.
    pub crew_left_behind: u32,
    /// Game tick the next ship is due to appear, if one is scheduled. `None`
    /// with no pad, or while a ship circles.
    pub next_arrival: Option<u64>,
}

impl Traffic {
    /// Ships that wanted to land: landed, circling or turned away.
    pub fn arrived(&self) -> u32 {
        self.landed + self.turned_away + self.circling
    }
}
