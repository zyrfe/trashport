//! Pest tuning that is the same for every pest: how often things are
//! checked, where nests may sit, job priorities. Per-pest growth, appetite,
//! arrival and damage live in `assets/data/pests.ron`. Job priorities come
//! from the shared scale, [`JobPriority`].
//!
//! Times are in simulation ticks, 10 per second of game time at 1x. A game
//! hour is 150 ticks and a game day 3600.

use protocol::clock::TICKS_PER_DAY;
use protocol::grime::JobPriority;

/// Seed of the pests' random source. Runs with the same seed repeat.
pub const SEED: u64 = 0x5045_5354_5300_0001;

/// Ticks in one game hour.
pub const HOUR_TICKS: u64 = TICKS_PER_DAY / 24;

/// Nests grow, eat, foul, chew and are spotted every this many ticks: six
/// times a game hour.
pub const UPDATE_TICKS: u64 = 25;

/// Arrival and spreading are rolled once a game hour, so `chance_per_hour`
/// in the data means what it says.
pub const ARRIVAL_TICKS: u64 = HOUR_TICKS;

/// The report is refreshed this often.
pub const REPORT_TICKS: u64 = 25;

/// Starving nests lose at least this many critters a game day, so a nest
/// whose food is gone dies out instead of dwindling for ever.
pub const STARVE_MIN_PER_DAY: f32 = 3.0;

/// A nest with fewer critters than this has died out.
pub const DEAD_BELOW: f32 = 0.5;

/// Food that supports fewer critters than this supports none: a few crumbs
/// on a shelf do not keep a colony going, so a cleaned-up nest starves out
/// even beside a stocked cabinet.
pub const VIABLE_CRITTERS: f32 = 5.0;

// Where a nest may sit. A tile scores shelter for each thing that hides it;
// only tiles scoring at least `MIN_SHELTER` are used, so nests never sit in
// the open or the middle of a walkway.

/// Each wall on one of the tile's four edges. A corner has two.
pub const WALL_SHELTER: i32 = 3;
/// A bin on one of the eight tiles around.
pub const BIN_SHELTER: i32 = 4;
/// Beside or behind an object that blocks movement (not in front of it).
pub const OBJECT_SHELTER: i32 = 2;
/// The edge of the site.
pub const EDGE_SHELTER: i32 = 1;
/// Inside a room that holds food (a diner, a snack bar, a room with shelves
/// of what the pest eats), on a tile that is sheltered already: nests
/// prefer the back of a diner to a corner of the apron.
pub const FOOD_ROOM_SHELTER: i32 = 2;
/// The least shelter a nest site needs.
pub const MIN_SHELTER: i32 = 2;

/// A nest built over by an object moves to the best site within this many
/// tiles.
pub const MOVE_RADIUS: i32 = 3;

/// Priority of a `ClearNest` job for a fresh nest. It rises by one for every
/// [`CLEAR_PRIORITY_STEP`] critters, up to [`CLEAR_PRIORITY_MAX`]; a posted
/// job is raised in place as its nest grows.
pub const CLEAR_PRIORITY: u8 = JobPriority::SOON;
pub const CLEAR_PRIORITY_STEP: u16 = 15;
pub const CLEAR_PRIORITY_MAX: u8 = JobPriority::CRITICAL;

/// Survivors who re-seed after a clearing number at least this many.
pub const MIN_SURVIVORS: f32 = 2.0;
