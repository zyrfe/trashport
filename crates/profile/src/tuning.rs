//! Profile tuning: every number a designer may want to change, in one place.
//! The classes, their objectives and rewards, and the appeal of objects live
//! in `assets/data/port_classes.ron`.
//!
//! Times are in simulation ticks, 10 per second of game time at 1x. A game
//! day is 3600 ticks.

use protocol::clock::TICKS_PER_DAY;

/// Reputation of a new port.
pub const START_REPUTATION: f32 = 35.0;

/// The reputation target before any term: what a port that is neither good
/// nor bad at anything is worth.
pub const BASE_REPUTATION: f32 = 35.0;

/// Reputation closes `1 - exp(-ticks / REPUTATION_TAU_TICKS)` of the gap to
/// its target over `ticks`: about 86% in a game day.
pub const REPUTATION_TAU_TICKS: f64 = TICKS_PER_DAY as f64 / 2.0;

/// Ship visits and customer outcomes fade from memory with this time
/// constant, so the port is judged on roughly the last game day.
pub const MEMORY_TAU_TICKS: f64 = TICKS_PER_DAY as f64;

/// How often the profile is worked out and published: 3 seconds at 1x.
pub const UPDATE_TICKS: u64 = 30;

// -- Reputation terms. Each term's score runs from -1 to 1 and its weight is
// the most points it adds or takes away.
//
// Customer mood counts complaints about service only (prices, sold out,
// unreachable, nobody serving, nowhere to sit). Complaints about filth and
// broken machines used to count there as well as in their own terms; now
// they count once, in cleanliness and breakdowns, which take a little of
// mood's old weight to keep the port as sensitive to mess as before:
// 30 + 22 + 18 + 14 + 12 = 96 points either way of the base.

pub const SHIP_SERVICE_WEIGHT: f32 = 30.0;
pub const CUSTOMER_MOOD_WEIGHT: f32 = 22.0;
pub const CLEANLINESS_WEIGHT: f32 = 18.0;
pub const BREAKDOWNS_WEIGHT: f32 = 14.0;
pub const PESTS_WEIGHT: f32 = 12.0;

/// Ship service and customer mood score `(good - bad) / (good + bad + prior)`
/// over recent events. The prior keeps one visit from swinging the score
/// all the way.
pub const SHIP_PRIOR: f64 = 2.0;
pub const CUSTOMER_PRIOR: f64 = 4.0;

/// What each ship outcome counts as, good and bad.
pub const SHIP_SERVED: f64 = 1.0;
/// Got some fuel but not all: half good, half bad.
pub const SHIP_SHORT_GOOD: f64 = 0.5;
pub const SHIP_SHORT_BAD: f64 = 0.5;
/// Every pad was taken for as long as the ship could circle, so it went
/// elsewhere. They never landed, but they will talk. Ships that circle and
/// then land count as served or not like any other.
pub const SHIP_TURNED_AWAY: f64 = 0.75;
pub const SHIP_FUEL_TOO_EXPENSIVE: f64 = 1.0;
pub const SHIP_NO_FUEL: f64 = 1.0;
/// Per crew member left behind.
pub const SHIP_CREW_LEFT_BEHIND: f64 = 1.0;
/// Per passenger left behind. A bus-load stranded is still a disaster.
pub const SHIP_PASSENGER_LEFT_BEHIND: f64 = 0.25;
pub const SHIP_RECALLED: f64 = 0.25;

/// The cleanliness rating that is neither good nor bad, and how far either
/// side of it reaches a full score.
pub const CLEANLINESS_NEUTRAL: f32 = 60.0;
pub const CLEANLINESS_SPAN: f32 = 40.0;

/// The fraction of wearing objects out of order that scores -1.
pub const BROKEN_FRACTION_WORST: f32 = 0.34;

/// Discovered nests that score -1.
pub const NESTS_WORST: f32 = 4.0;

// -- Traffic

/// Appeal raises traffic by up to this fraction, with diminishing returns:
/// `1 + MAX * appeal / (appeal + HALF)`, so appeal 20 gives 1.25.
pub const APPEAL_TRAFFIC_MAX: f32 = 0.5;
pub const APPEAL_TRAFFIC_HALF: f32 = 20.0;

/// Reputation scales traffic from MIN at 0 to MAX at 100, 1.0 at 50.
pub const REPUTATION_TRAFFIC_MIN: f32 = 0.85;
pub const REPUTATION_TRAFFIC_MAX: f32 = 1.15;
