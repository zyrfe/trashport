//! Ship tuning: every number a designer may want to change, in one place.
//! Per-class crew, fuel and price limits live in `assets/data/ships.ron`.
//!
//! Times are in simulation ticks, 10 per second of game time at 1x. A game
//! hour is 150 ticks.

/// Seed of the ships' random source. Runs with the same seed repeat.
pub const SEED: u64 = 0x5348_4950_5300_0001;

/// Mean ticks between ships wanting to land, with no landing fee, at
/// traffic multiplier 1. 300 ticks is 30 seconds at 1x, 2 game hours; at the
/// default 20-credit fee about 2.8 game hours.
///
/// A visit to one pad takes 3 to 6 game hours (landing, fuelling, the crew's
/// shopping, lift-off), so a single pad is busy most of the time and ships
/// often find it taken; [`HOLD_TICKS`] of circling lets most of them wait
/// for it rather than leave.
pub const BASE_ARRIVAL_TICKS: f64 = 300.0;

/// Each gap between arrivals is the mean times a random factor in
/// `1 - SPREAD ..= 1 + SPREAD`.
pub const ARRIVAL_SPREAD: f64 = 0.4;

/// The landing fee stretches the mean gap by `exp(fee / LANDING_FEE_SCALE)`:
/// at 20 credits ships come 28% less often than free, at 60 credits 63%
/// less. Fee income per hour peaks at a fee of `LANDING_FEE_SCALE`, but each
/// ship scared away also takes its fuel and shopping elsewhere.
pub const LANDING_FEE_SCALE: f64 = 60.0;

/// A ship that finds every pad taken circles for up to this long, landing
/// on the first pad to come free; after it, it goes elsewhere and counts as
/// turned away. 300 ticks is two game hours. While it circles no other ship
/// is due, so a busy port holds arrivals back instead of turning them away.
pub const HOLD_TICKS: u64 = 300;

/// Passenger ships (classes with passengers aboard) come to an appealing
/// port more often than its other traffic: a class's frequency is
/// multiplied by `1 + PASSENGER_APPEAL_MAX * appeal / (appeal +
/// PASSENGER_APPEAL_HALF)`, from `PortProfile::appeal`. Tour operators send
/// their buses where there is something to see; a pad and a pump is not
/// it, a promenade is. At appeal 20 the share of buses is twice what it
/// was.
pub const PASSENGER_APPEAL_MAX: f64 = 2.0;
pub const PASSENGER_APPEAL_HALF: f64 = 20.0;

/// When the first landing pad appears, the first ship is due this soon.
pub const FIRST_ARRIVAL_TICKS: u64 = 100;

/// Warning before a ship lands; the pad is reserved from here on.
pub const INBOUND_TICKS: u64 = 50;

/// Descent onto the pad: 8 seconds at 1x.
pub const LANDING_TICKS: u64 = 80;

/// Lift-off and climb out: 8 seconds at 1x.
pub const DEPARTING_TICKS: u64 = 80;

/// Gap between crew members coming down the ramp.
pub const CREW_INTERVAL_TICKS: u64 = 12;

/// Passengers come down the ramp in groups of 1 to this many.
pub const PASSENGER_GROUP_MAX: u8 = 4;

/// Gap between groups of passengers coming down the ramp.
pub const PASSENGER_GROUP_INTERVAL_TICKS: u64 = 20;

/// Passengers are told to start back for the ship this long before its
/// layover ends, so most are aboard when it does: 120 ticks is 48 game
/// minutes.
pub const PASSENGER_RETURN_TICKS: u64 = 120;

/// Longest time docked before the captain recalls the crew, for a ship with
/// no layover: 450 ticks is three game hours. Usually it calls them sooner,
/// [`FUELLED_RECALL_TICKS`] after fuelling ends; this caps a slow refuel. A
/// ship with a layover recalls everyone when it ends. Only a crew still out
/// at this cap counts in `Traffic::recalled`.
pub const MAX_STAY_TICKS: u64 = 450;

/// A ship on a refuelling stop (no layover) calls its crew back this long
/// after fuelling ends: an hour for a drink and a snack, not an afternoon
/// in the lounge. Pad turnover is income. Never later than
/// [`MAX_STAY_TICKS`] after docking.
pub const FUELLED_RECALL_TICKS: u64 = 150;

/// After a recall, how long the ship waits before leaving regardless.
pub const RECALL_GRACE_TICKS: u64 = 300;

/// Litres pumped per tick: 40 litres a second, before research's
/// `FuelFlowRate`.
pub const FUEL_LITRES_PER_TICK: u32 = 4;

/// A ship whose only pumps are out of order waits this long for a repair
/// before giving up on fuel.
pub const BROKEN_PUMP_PATIENCE_TICKS: u64 = 200;

/// Tiles under a docked hull are kept clear of walkers when their centre is
/// at least this far inside the hull's footprint, in metres.
pub const HULL_TILE_MARGIN: f32 = 0.1;

/// A pump fuels a pad if the centre of its footprint is within this many
/// metres, along the ground, of the pad's `fuel` socket, on the same level.
pub const PUMP_REACH: f32 = 3.0;

/// Callsign prefixes for ship classes that list none.
pub const FALLBACK_CALLSIGNS: &[&str] = &["SHIP"];
