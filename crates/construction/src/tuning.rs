//! How long building takes and how urgent it is.
//!
//! Work is in ticks of a technician's work at the spot (10 a second at
//! normal speed, before `Factor::StaffWorkSpeed`).

use protocol::grime::JobPriority;

/// Laying one tile of floor.
pub const FLOOR_WORK: u32 = 15;
/// Taking up one tile of floor.
pub const FLOOR_REMOVAL_WORK: u32 = 8;
/// Raising one edge of wall or doorway.
pub const WALL_WORK: u32 = 25;
/// Taking down one edge of wall.
pub const WALL_REMOVAL_WORK: u32 = 12;
/// Putting an object together: this, plus one tick per
/// [`OBJECT_CREDITS_PER_TICK`] of its price, up to [`OBJECT_WORK_MAX`]. Dear
/// things are big or fiddly.
pub const OBJECT_WORK_BASE: u32 = 30;
pub const OBJECT_CREDITS_PER_TICK: i64 = 10;
pub const OBJECT_WORK_MAX: u32 = 300;
/// Taking an object apart is this fraction of putting it together.
pub const DEMOLISH_FRACTION: f32 = 0.5;

/// What the player orders comes before routine upkeep and after anything
/// broken.
pub const BUILD_PRIORITY: u8 = JobPriority::SOON;

/// How often, in ticks, blueprints waiting on other work are looked at
/// again to see whether they can be started.
pub const READY_CHECK_TICKS: u64 = 5;
