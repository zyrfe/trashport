//! Guide tuning: every number a designer may want to change, in one place.
//! The steps, their conditions and rewards live in `assets/data/guide.ron`.
//!
//! Times are in simulation ticks, 10 per second of game time at 1x.

/// How often the active steps are checked and the guide published: one
/// second at 1x.
pub const UPDATE_TICKS: u64 = 10;

/// Customers use an object from the nearest walkable tile within this many
/// tiles of its `use` socket, as the peons look for one
/// (`peons::tuning::NEAREST_WALKABLE_RADIUS`).
pub const USE_TILE_RADIUS: u32 = 3;
