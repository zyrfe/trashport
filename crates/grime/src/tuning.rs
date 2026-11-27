//! Grime tuning: every number a designer may want to change, in one place.
//! The visible grime stages and the crust thresholds are in
//! `protocol::grime` (`GRIME_DUSTY`, `GRIME_GRIMY`, `GRIME_FILTHY`,
//! `CRUST_GRIME`, `ENCRUSTED`, `ENCRUSTED_GRIME`), so client and server
//! agree on them, and so is the job priority scale ([`JobPriority`]).
//!
//! Times are in simulation ticks, 10 per second of game time at 1x. A game
//! hour is 150 ticks and a game day 3600.
//!
//! Grime runs 0 to 255 per tile. Litter counts pieces of rubbish per tile.
//! Crust counts game hours a tile has been left grimy.

use protocol::clock::TICKS_PER_DAY;
use protocol::economy::GoodKind;
use protocol::grime::JobPriority;

/// Ticks in one game hour.
pub const HOUR_TICKS: u64 = TICKS_PER_DAY / 24;

// ---------------------------------------------------------------------------
// Foot traffic

/// Grime a typical walker leaves on each hard-surface tile it steps onto.
/// Fractions add up per walker, so 0.5 is one unit every other step.
pub const STEP_GRIME: f32 = 0.8;

/// Mess multiplier per species id, until `SpeciesDef` carries its own. A
/// species not listed uses [`DEFAULT_SPECIES_MESS`].
pub const SPECIES_MESS: &[(&str, f32)] = &[
    ("axolotl", 0.8),
    ("toad", 1.5),
    ("bruiser", 1.3),
    ("octopod", 1.8),
];

pub const DEFAULT_SPECIES_MESS: f32 = 1.0;

/// Staff wipe their feet: their mess is scaled by this on top of their
/// species'.
pub const STAFF_MESS: f32 = 0.4;

/// Bare desert holds no grime (sand is dirt already, and nobody mops it),
/// but feet that cross it carry dust: this many hard-surface steps after
/// leaving the sand each leave [`DUST_GRIME`] more.
pub const DUST_STEPS: u8 = 4;

/// Extra grime per dusty step.
pub const DUST_GRIME: f32 = 1.0;

/// Grime left on the tile a peon used an object from without buying
/// anything (a toilet, a sink, a seat), before the room's mess factor.
pub const USE_GRIME: f32 = 0.5;

// ---------------------------------------------------------------------------
// Rooms

/// Foot traffic and use leave this many times the usual grime on the tiles
/// of a room of these types (by id in `rooms.ron`). A type not listed is 1.
/// Restrooms get dirty fastest.
pub const ROOM_MESS: &[(&str, f32)] = &[("restroom", 2.5), ("diner", 1.4), ("snack_bar", 1.2)];

/// A sale made in a room of these types leaves this many times the litter
/// a loose cabinet's does, unless the room has a bin in it. A type not
/// listed is 1.
pub const ROOM_LITTER: &[(&str, f32)] = &[("diner", 2.0), ("snack_bar", 1.5)];

/// The mess factor of a room type, from [`ROOM_MESS`].
pub fn room_mess(kind: &str) -> f32 {
    lookup(ROOM_MESS, kind)
}

/// The litter factor of a room type with no bin in it, from [`ROOM_LITTER`].
pub fn room_litter(kind: &str) -> f32 {
    lookup(ROOM_LITTER, kind)
}

fn lookup(table: &[(&str, f32)], kind: &str) -> f32 {
    table
        .iter()
        .find(|(id, _)| *id == kind)
        .map_or(1.0, |(_, factor)| *factor)
}

// ---------------------------------------------------------------------------
// Ship exhaust

/// Grime at the centre of the blast when a ship touches down (enters
/// `Docked`) and again when it lifts off (enters `Departing`).
pub const EXHAUST_GRIME: f32 = 10.0;

/// The blast fades to nothing this many metres from the ship's berth. A
/// 12 x 12 pad has its edges 6 m out and its corners 8.5 m.
pub const EXHAUST_RADIUS: f32 = 7.0;

// ---------------------------------------------------------------------------
// Litter and bins

/// A buyer is done with what they bought this long after the sale.
pub const LITTER_DELAY_TICKS: u64 = 30;

/// Pieces of rubbish per unit sold, by kind of good: a can, a wrapper, a
/// plate's worth of scraps and napkins, a souvenir's bag. Fuel makes none.
/// Fractions add up across sales.
pub fn litter_per_unit(kind: GoodKind) -> f32 {
    match kind {
        GoodKind::Drink | GoodKind::Food => 1.0,
        GoodKind::Meal => 2.0,
        GoodKind::Retail => 0.5,
        GoodKind::Fuel => 0.0,
    }
}

/// A bin takes rubbish from a buyer whose feet are within this many metres
/// of the centre of its footprint, on the same level.
pub const BIN_REACH: f32 = 4.0;

/// Pieces of rubbish a bin holds. A small stop fills one in about a day.
pub const BIN_CAPACITY: u8 = 12;

// ---------------------------------------------------------------------------
// Cleaning jobs

/// How often the cleaning jobs are checked: posted, re-prioritised and
/// cancelled.
pub const JOB_SCAN_TICKS: u64 = 10;

/// A tile with this much grime or more gets a cleaning job.
pub const CLEAN_AT_GRIME: u8 = 60;

/// A tile with this many pieces of litter or more gets a cleaning job.
pub const CLEAN_AT_LITTER: u8 = 1;

/// A cleaning job is withdrawn when its tile has less grime than this and
/// no litter. Below [`CLEAN_AT_GRIME`] so jobs do not flicker.
pub const CANCEL_BELOW_GRIME: u8 = 30;

/// Priority of a cleaning job just over the threshold. One more for each
/// grime stage above dusty, so filthy is [`JobPriority::SOON`], and more
/// for litter, up to [`CLEAN_PRIORITY_MAX`].
pub const CLEAN_PRIORITY: u8 = JobPriority::ROUTINE;
pub const CLEAN_PRIORITY_MAX: u8 = JobPriority::URGENT;

/// Priority added by litter on the tile, and by every
/// [`LITTER_PRIORITY_STEP`] pieces more.
pub const LITTER_PRIORITY: u8 = 1;
pub const LITTER_PRIORITY_STEP: u8 = 4;

/// Ticks of work to clean a tile: a base, plus per 10 grime, plus per piece
/// of litter.
pub const CLEAN_WORK_BASE: u32 = 15;
pub const CLEAN_WORK_PER_10_GRIME: u32 = 3;
pub const CLEAN_WORK_PER_LITTER: u32 = 4;

/// Mopping a tile also wipes this share of the grime off its eight
/// neighbours, in percent. Litter is only picked up on the tile itself.
pub const CLEAN_SPLASH_PERCENT: u32 = 50;

/// A bin this full or fuller, in pieces, gets an emptying job.
pub const EMPTY_BIN_AT: u8 = 9;

/// Priority of emptying a bin that is getting full, and one that is full
/// (rubbish goes on the floor until it is emptied).
pub const EMPTY_BIN_PRIORITY: u8 = JobPriority::SOON;
pub const FULL_BIN_PRIORITY: u8 = JobPriority::URGENT;

/// Ticks of work to empty a bin.
pub const EMPTY_BIN_WORK: u32 = 25;

// ---------------------------------------------------------------------------
// Fading and encrusting

/// Light grime fades: every [`DECAY_TICKS`], each tile with less grime than
/// [`DECAY_BELOW`] loses [`DECAY_POINTS`], as a film too faint to show is
/// scuffed and blown off. Footprints on a tile nobody uses any more go by
/// themselves; a walkway still builds up, because feet add faster. Visible
/// dust stays until it is mopped: fading it too would only hold tiles in
/// the dusty stage longer before they earn a cleaning job.
pub const DECAY_TICKS: u64 = HOUR_TICKS;
pub const DECAY_BELOW: u8 = protocol::grime::GRIME_DUSTY;
pub const DECAY_POINTS: u8 = 1;

/// The weather on tiles with no floor laid (bare ground, landing pads):
/// every [`WIND_TICKS`] each loses [`WIND_GRIME`] grime and one piece of
/// litter, blown away. Four game hours: a busy pad still gets grimy where
/// the crews walk, and a lone cabinet's corner gets scruffy over a few
/// days rather than buried in one.
pub const WIND_TICKS: u64 = HOUR_TICKS * 4;
pub const WIND_GRIME: u8 = 2;

/// Crust grows once a game hour on every tile with at least
/// `protocol::grime::CRUST_GRIME`, so `ENCRUSTED` is in game hours.
pub const CRUST_TICKS: u64 = HOUR_TICKS;

/// A deep clean of an encrusted tile: much more work than mopping, plus
/// [`CLEAN_WORK_PER_LITTER`] per piece of litter, at this priority. The
/// scrubber clears grime and crust from the tile and its eight neighbours,
/// and the litter on the tile.
pub const DEEP_CLEAN_WORK: u32 = 300;
pub const DEEP_CLEAN_PRIORITY: u8 = JobPriority::SOON;

// ---------------------------------------------------------------------------
// Cleanliness rating

/// How often the [`protocol::grime::Cleanliness`] summary is refreshed. 50
/// ticks is 5 seconds at 1x, 20 game minutes.
pub const SUMMARY_TICKS: u64 = 50;

/// The rating is 100 less penalties for grime, litter and full bins.
///
/// Grime: each tile counts by its stage (dusty, grimy, filthy) as these
/// fractions of a "bad tile"; bad tiles as a share of the surface, times
/// [`GRIME_PENALTY_SCALE`], up to [`GRIME_PENALTY_MAX`]. A surface a fifth
/// filthy loses 40.
pub const STAGE_BADNESS: [f32; 3] = [0.2, 0.6, 1.0];
pub const GRIME_PENALTY_SCALE: f32 = 200.0;
pub const GRIME_PENALTY_MAX: f32 = 60.0;

/// Litter: this many points per piece for every 100 tiles of surface, up to
/// [`LITTER_PENALTY_MAX`]. On a 200-tile stop each piece costs 1.5.
pub const LITTER_PENALTY_PER_100_TILES: f32 = 3.0;
pub const LITTER_PENALTY_MAX: f32 = 40.0;

/// Full bins: points per full bin, up to the maximum.
pub const FULL_BIN_PENALTY: f32 = 4.0;
pub const FULL_BIN_PENALTY_MAX: f32 = 12.0;

/// Surfaces smaller than this count as this big, so a tiny port is not
/// ruined by one dirty tile.
pub const RATING_MIN_SURFACE: u32 = 100;

/// An encrusted tile counts this much more than its stage says.
pub const ENCRUSTED_BADNESS: f32 = 0.4;

// ---------------------------------------------------------------------------
// Room cleanliness

/// How often each room's cleanliness is looked at. Only rooms whose tiles,
/// bins or nests changed since are counted again.
pub const ROOM_TICKS: u64 = 50;

/// A room's cleanliness, in points of room quality: [`ROOM_CLEAN_BONUS`]
/// for a spotless room, less the losses below.
pub const ROOM_CLEAN_BONUS: f32 = 5.0;

/// Grime: the room's tiles counted by stage as in [`STAGE_BADNESS`] (and
/// [`ENCRUSTED_BADNESS`]), as a share of its area, times this, up to the
/// maximum. A diner a third filthy loses 20.
pub const ROOM_GRIME_SCALE: f32 = 60.0;
pub const ROOM_GRIME_MAX: f32 = 30.0;

/// Litter: points per piece on the room's floor, up to the maximum.
pub const ROOM_LITTER_POINTS: f32 = 2.0;
pub const ROOM_LITTER_MAX: f32 = 15.0;

/// Full bins in the room: points each, up to the maximum.
pub const ROOM_FULL_BIN_POINTS: f32 = 5.0;
pub const ROOM_FULL_BIN_MAX: f32 = 10.0;

/// Discovered pest nests on the room's tiles: points each, plus one for
/// every [`ROOM_CRITTERS_PER_POINT`] critters in them, up to the maximum.
/// Undiscovered nests cost nothing, since nobody knows about them.
pub const ROOM_NEST_POINTS: f32 = 10.0;
pub const ROOM_CRITTERS_PER_POINT: f32 = 10.0;
pub const ROOM_NEST_MAX: f32 = 20.0;
