//! Cleanliness: grime from foot traffic and ship exhaust, litter, bins,
//! crust, the cleaning jobs they create, and how clean each room is.
//!
//! Shared types live in `protocol::grime`; this crate registers them and
//! owns the rules. Grime, litter and crust are tile fields
//! ([`FieldKind::Grime`], [`FieldKind::Litter`], [`FieldKind::Crust`]) in
//! [`fields::Fields`]. Everything here runs on the server only, on the
//! fixed tick.
//!
//! # Where mess comes from
//!
//! - **Feet.** Each time a walking peon steps onto a new hard-surface tile
//!   (a floor or a landing pad) it leaves [`tuning::STEP_GRIME`], scaled by
//!   its species ([`tuning::SPECIES_MESS`]) and, for staff,
//!   [`tuning::STAFF_MESS`]. On the tiles of a room the room's type scales
//!   it again ([`tuning::ROOM_MESS`]): restrooms get dirty fastest.
//! - **Use.** A peon who uses an object without buying anything (a toilet,
//!   a sink, a seat; `ObjectUsed`) leaves [`tuning::USE_GRIME`] on the tile
//!   they used it from, scaled by the room's type the same way.
//! - **The outdoor rule.** Bare desert holds no grime at all: sand is dirt
//!   already and nobody mops it. Feet that cross it pick up dust and leave
//!   extra grime on the next few hard tiles ([`tuning::DUST_STEPS`]).
//!   Grime on a tile that stops being hard surface (its floor is
//!   bulldozed) is gone, and so is grime, crust and litter under a new
//!   object that blocks movement. Litter does lie on the sand.
//! - **Exhaust.** When a ship touches down (enters `Docked`) and when it
//!   lifts off (enters `Departing`), hard tiles within
//!   [`tuning::EXHAUST_RADIUS`] of its berth get grime fading from
//!   [`tuning::EXHAUST_GRIME`] at the centre.
//! - **Litter.** On every [`Sold`] that is not fuel, the buyer is done with
//!   it [`tuning::LITTER_DELAY_TICKS`] later: [`tuning::litter_per_unit`]
//!   pieces per unit, more for a sale in a diner or snack bar with no bin
//!   ([`tuning::ROOM_LITTER`]). If the room the buyer then stands in has a
//!   bin with room, or a bin with room is within [`tuning::BIN_REACH`],
//!   the bin's fill goes up; otherwise the rubbish lands on their tile. A
//!   buyer who has gone (boarded their ship) took it with them.
//!
//! Research's `Factor::GrimeBuildup` scales the grime from feet, use and
//! exhaust and the litter from sales. A missing `Modifiers` resource is
//! neutral.
//!
//! # Grime over time
//!
//! See [`ageing`]: grime too faint to show fades by itself
//! ([`tuning::DECAY_BELOW`]). Grime at grimy or worse left alone grows
//! crust, counted in the game hours it has been left, and at
//! `protocol::grime::ENCRUSTED` hours the tile is encrusted: mopping no
//! longer gets it below grimy, and it needs a deep clean, which scrubs the
//! tile and its eight neighbours.
//!
//! # Bins
//!
//! Every placed object whose definition has `kind: bin` gets a replicated
//! [`Bin`] with [`tuning::BIN_CAPACITY`]. A full bin takes nothing.
//!
//! # Jobs
//!
//! Every [`tuning::JOB_SCAN_TICKS`] the crate posts one `CleanTile` job per
//! tile with grime at or above [`tuning::CLEAN_AT_GRIME`] or litter at or
//! above [`tuning::CLEAN_AT_LITTER`], a deep clean (a `CleanTile` job of
//! [`tuning::DEEP_CLEAN_WORK`]) per encrusted tile, and an `EmptyBin` job
//! per bin at or above [`tuning::EMPTY_BIN_AT`]. Priorities come from the
//! shared scale, `protocol::grime::JobPriority`. Dirtier tiles get higher
//! priority and more work; a job whose tile gets dirtier has its priority
//! raised in place, keeping its progress and its worker. Jobs that no
//! longer apply are cancelled. On `JobFinished` the tile is cleaned (and its
//! neighbours partly, see [`tuning::CLEAN_SPLASH_PERCENT`]), deep cleaned
//! with its neighbours, or the bin emptied.
//!
//! # Summaries
//!
//! [`Cleanliness`] is refreshed every [`tuning::SUMMARY_TICKS`]: a 0 to 100
//! rating and the counts behind it. See [`summary::rate`].
//!
//! Each room's cleanliness is fed to the rooms crate as the `Cleanliness`
//! term of its quality (`SetRoomQuality`), from the grime, crust and litter
//! on its tiles, its full bins and the discovered pest nests in it. See
//! [`room_quality`]: it is looked at every [`tuning::ROOM_TICKS`], and counted
//! again only for rooms where something changed.
//!
//! Tuning values are in [`tuning`].

pub mod ageing;
mod cleaning;
mod litter;
mod save;
pub mod room_quality;
pub mod summary;
mod traffic;
pub mod tuning;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy_replicon::prelude::*;
use build::ObjectIndex;
use clock::SimSet;
use grid::Grid;
use jobs::JobsSystems;
use net::is_server;
use protocol::coords::{LEVEL_HEIGHT, Level, TilePos};
use protocol::defs::{GameData, ObjectLayer};
use protocol::economy::Sold;
use protocol::fields::FieldKind;
use protocol::grime::{Bin, Cleanliness};
use protocol::jobs::JobFinished;
use protocol::peons::ObjectUsed;
use protocol::research::{Factor, Modifiers};
use protocol::rooms::SetRoomQuality;
use rooms::{RoomMap, RoomRecord, Rooms};

pub use cleaning::{CleaningJobs, clean_spec, clean_tile, deep_clean_tile, deep_spec};
pub use litter::{LitterCarry, PendingLitter, Rubbish};
pub use room_quality::{RoomCleanliness, RoomCounts};

pub struct GrimePlugin;

/// The grime systems that read the job board and apply finished jobs, in
/// [`SimSet::Main`] before the board's own upkeep. Mess is laid down in
/// [`GrimeMess`].
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GrimeJobs;

/// The grime systems that lay down mess and refresh the summaries, in
/// [`SimSet::Late`], after everything has moved this tick.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GrimeMess;

impl Plugin for GrimePlugin {
    fn build(&self, app: &mut App) {
        ::save::SaveAppExt::add_save_section::<save::GrimeSection>(app);
        app.replicate::<Bin>()
            .replicate_resource::<Cleanliness>()
            // Each is registered by its own crate too; adding a message
            // twice is harmless and keeps this plugin usable on its own.
            .add_message::<Sold>()
            .add_message::<ObjectUsed>()
            .add_message::<JobFinished>()
            .add_message::<SetRoomQuality>()
            .init_resource::<traffic::Walkers>()
            .init_resource::<traffic::ShipPhases>()
            .init_resource::<traffic::UseCarry>()
            .init_resource::<PendingLitter>()
            .init_resource::<LitterCarry>()
            .init_resource::<CleaningJobs>()
            .init_resource::<RoomCleanliness>()
            .add_observer(litter::fit_bin)
            .add_systems(Startup, summary::spawn_cleanliness.run_if(is_server))
            .configure_sets(
                FixedUpdate,
                (
                    GrimeJobs.in_set(SimSet::Main).before(JobsSystems),
                    GrimeMess.in_set(clock::SimStep::Books),
                ),
            )
            .add_systems(
                FixedUpdate,
                (cleaning::apply_finished, cleaning::scan_jobs)
                    .chain()
                    .in_set(GrimeJobs),
            )
            .add_systems(
                FixedUpdate,
                (
                    traffic::foot_traffic,
                    traffic::use_mess,
                    traffic::ship_exhaust,
                    litter::collect_sales,
                    litter::drop_litter,
                    ageing::age_grime,
                    summary::refresh,
                    room_quality::refresh_rooms,
                )
                    .chain()
                    .in_set(GrimeMess),
            );
    }
}

/// What a tile is made of, as far as grime is concerned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    /// A floor or a ground-layer object such as a landing pad. Holds grime.
    Hard,
    /// Bare desert on the ground level. Holds no grime, but litter lies on it.
    Sand,
    /// Nothing to stand on: an upper level with no floor.
    Void,
}

/// The surface of `tile`.
pub fn surface(grid: &Grid, index: &ObjectIndex, tile: TilePos) -> Surface {
    if grid.has_floor(tile) || index.at(tile, ObjectLayer::Ground).is_some() {
        Surface::Hard
    } else if tile.level == 0 {
        Surface::Sand
    } else {
        Surface::Void
    }
}

/// Whether an object stands on `tile` that blocks movement, so nothing
/// lies on the tile and nobody can clean it.
pub fn is_covered(index: &ObjectIndex, data: &GameData, tile: TilePos) -> bool {
    index
        .at(tile, ObjectLayer::Standard)
        .and_then(|entity| index.get(entity))
        .and_then(|object| data.object(&object.def))
        .is_some_and(|def| def.blocks_movement)
}

/// The level a position is on, as peons reckon it.
pub fn level_at(pos: Vec3) -> Level {
    (pos.y / LEVEL_HEIGHT + 0.25)
        .floor()
        .clamp(0.0, Level::MAX as f32) as Level
}

/// The tile under a position.
pub fn tile_under(pos: Vec3) -> TilePos {
    TilePos::from_world(pos, level_at(pos))
}

/// Research's grime build-up factor, neutral without research.
pub fn buildup(modifiers: Option<&Modifiers>) -> f32 {
    modifiers.map_or(1.0, |modifiers| modifiers.get(Factor::GrimeBuildup))
}

/// The rooms tiles and objects are in, on the server. Without the rooms
/// plugin every tile is in no room.
#[derive(SystemParam)]
pub struct RoomFinder<'w> {
    map: Option<Res<'w, RoomMap>>,
    rooms: Option<Res<'w, Rooms>>,
}

impl RoomFinder<'_> {
    /// The room `tile` is in.
    pub fn at(&self, tile: TilePos) -> Option<&RoomRecord> {
        let id = self.map.as_ref()?.at(tile)?;
        self.rooms.as_ref()?.get(id)
    }

    /// The room an object stands wholly inside.
    pub fn of_object(&self, object: Entity) -> Option<&RoomRecord> {
        let rooms = self.rooms.as_ref()?;
        rooms.get(rooms.room_of_object(object)?)
    }

    /// How messy feet and use are on `tile`, for its room's type.
    pub fn mess_at(&self, tile: TilePos) -> f32 {
        self.at(tile)
            .map_or(1.0, |room| tuning::room_mess(room.kind()))
    }
}

/// The grime, litter and crust fields, for brevity.
const GRIME: FieldKind = FieldKind::Grime;
const LITTER: FieldKind = FieldKind::Litter;
const CRUST: FieldKind = FieldKind::Crust;

#[cfg(test)]
mod tests;
