//! Job board tuning: every number a designer may want to change, in one place.
//!
//! Times are in simulation ticks, 10 per second of game time at 1x. A game
//! hour is 150 ticks.

/// A job's effective priority rises by one for every this many ticks it has
/// waited, so old work far away is not starved by fresh work nearby. 600
/// ticks is four game hours.
pub const AGE_STEP_TICKS: u64 = 600;

/// Open jobs are bucketed in square cells of this many tiles for the
/// nearest-job search.
pub const CELL_SIZE: i32 = 16;

/// Distance, in tiles, added for each level between a worker and a job when
/// choosing the nearest one.
pub const LEVEL_DISTANCE: f32 = 12.0;

/// When the best band of jobs has nothing a worker can reach, the next band
/// down is searched, at most this many bands per claim.
pub const MAX_BANDS_PER_CLAIM: usize = 16;

/// Finished and cancelled jobs are remembered for [`crate::JobBoard::state`]
/// for this long. 3600 ticks is a game day.
pub const FINISHED_MEMORY_TICKS: u64 = 3600;

/// And at most this many of them.
pub const FINISHED_MEMORY_MAX: usize = 50_000;
