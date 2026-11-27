//! Wear tuning: every number a designer may want to change, in one place.
//! The thresholds the UI shows ([`protocol::wear::SERVICE_WEAR`],
//! [`protocol::wear::RISKY_WEAR`], [`protocol::wear::MAX_WEAR`]) live in
//! `protocol::wear`. What objects say when they break is in
//! `assets/data/breakdowns.ron`.
//!
//! Wear runs from 0 (new) to 100. Times are in simulation ticks, 10 per
//! second of game time at 1x. A game hour is 150 ticks and a game day 3600.
//! Job priorities come from the shared scale, [`JobPriority`].

use protocol::grime::JobPriority;

/// Seed of the wear random source. Runs with the same seed repeat.
pub const SEED: u64 = 0x5745_4152_5300_0001;

/// Age, grime and the condition shown to clients are updated every this
/// many ticks. Uses and pest damage count at once.
pub const UPDATE_TICKS: u64 = 30;

/// Wear from one use: one item sold off a shelf, or
/// [`FUEL_LITRES_PER_USE`] litres pumped.
pub const USE_WEAR: f32 = 1.0;

/// Litres of fuel that count as one use of a pump.
pub const FUEL_LITRES_PER_USE: f32 = 100.0;

/// Litres drawn from a tank that count as one use of it. A tank has a
/// valve and a float, not a pump and a hose, so it wears a quarter as fast
/// per litre. Drawn is whatever leaves its fuel stock; deliveries add, and
/// do not count.
pub const TANK_LITRES_PER_USE: f32 = 400.0;

/// Wear from age alone, per game day.
pub const AGE_WEAR_PER_DAY: f32 = 4.0;

/// How much faster an object standing in filth wears, from use and age:
/// 1 on clean or dusty tiles, rising to this at filthy. Measured as the
/// mean grime on the tiles under the object and the ring around it.
pub const FILTHY_WEAR_FACTOR: f32 = 2.0;

/// The chance that one use breaks an object, at [`protocol::wear::RISKY_WEAR`]
/// and at [`protocol::wear::MAX_WEAR`], in a straight line between. No
/// chance below the risky threshold.
pub const BREAK_CHANCE_AT_RISKY: f64 = 0.02;
pub const BREAK_CHANCE_AT_MAX: f64 = 0.35;

/// Wear left after preventive maintenance.
pub const SERVICED_WEAR: f32 = 5.0;
/// Wear left after a broken object is repaired.
pub const REPAIRED_WEAR: f32 = 10.0;

/// Preventive maintenance: a routine job of this many ticks of work.
pub const SERVICE_PRIORITY: u8 = JobPriority::ROUTINE;
pub const SERVICE_WORK: u32 = 60;

/// A breakdown: a critical job of this many ticks of work. A maintenance
/// job still unfinished when its object breaks is raised to this priority
/// in place, keeping its work and its technician.
pub const REPAIR_PRIORITY: u8 = JobPriority::CRITICAL;
pub const REPAIR_WORK: u32 = 120;

/// Said when `breakdowns.ron` has nothing for an object.
pub const FALLBACK_REASON: &str = "has stopped working";
