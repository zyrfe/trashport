//! Research tuning: every number a designer may want to change, in one place.
//! Projects, their costs and effects live in `assets/data/research.ron`.
//!
//! Times are in simulation ticks, 10 per second of game time at 1x. A game
//! hour is 150 ticks, a game day 3600.

use protocol::economy::Money;
use protocol::research::Funding;

/// Points one bench makes per game day at each funding level, before the
/// falloff for extra benches and research speed.
///
/// With one bench at normal funding the cheap gas-station projects (15 to
/// 30 points) take most of a game day each, and the first class's whole
/// row about four and a half days.
pub fn points_per_bench_day(funding: Funding) -> f32 {
    match funding {
        Funding::Off => 0.0,
        Funding::Low => 12.0,
        Funding::Normal => 24.0,
        Funding::High => 36.0,
    }
}

/// What each funding level costs per game day, port-wide, while at least
/// one bench stands. Higher funding costs more per point: about 12.5 credits
/// a point at low, 14.6 at normal and 22 at high, with one bench.
pub fn cost_per_day(funding: Funding) -> Money {
    match funding {
        Funding::Off => Money::ZERO,
        Funding::Low => Money::credits(150),
        Funding::Normal => Money::credits(350),
        Funding::High => Money::credits(800),
    }
}

/// Each bench after the best one makes this fraction of what the one before
/// it makes: 1, 0.6, 0.36... so two benches make 1.6 times one, three 1.96.
pub const BENCH_FALLOFF: f32 = 0.6;

/// How much faster a bench works with a researcher at it. Unused until
/// researchers exist as a staff role; see `bench_speed`.
pub const STAFFED_BENCH_FACTOR: f32 = 1.5;

/// Funding is paid in arrears, once a game hour.
pub const CHARGE_TICKS: u64 = 150;

/// [`protocol::research::ResearchState`] is refreshed this often, and
/// whenever something changes. 10 ticks is one second at 1x.
pub const PUBLISH_TICKS: u64 = 10;
