//! The wear rules as plain functions over plain numbers, so they can be
//! tested and tuned without a world.

use protocol::clock::TICKS_PER_DAY;
use protocol::economy::GoodKind;
use protocol::grime::{GRIME_DUSTY, GRIME_FILTHY};
use protocol::wear::{MAX_WEAR, RISKY_WEAR};

use crate::tuning;

/// How many uses a sale of `units` of a good of `kind` counts as: one per
/// item, or [`tuning::FUEL_LITRES_PER_USE`] litres pumped.
pub fn uses(kind: GoodKind, units: u32) -> f32 {
    match kind {
        GoodKind::Fuel => units as f32 / tuning::FUEL_LITRES_PER_USE,
        GoodKind::Drink | GoodKind::Food | GoodKind::Meal | GoodKind::Retail => units as f32,
    }
}

/// How many uses drawing `litres` out of a fuel tank counts as.
pub fn tank_uses(litres: u32) -> f32 {
    litres as f32 / tuning::TANK_LITRES_PER_USE
}

/// How much faster an object wears for the grime around it: 1 at dusty or
/// cleaner, [`tuning::FILTHY_WEAR_FACTOR`] at filthy or worse.
pub fn grime_factor(mean_grime: f32) -> f32 {
    let dirt = (mean_grime - GRIME_DUSTY as f32) / (GRIME_FILTHY - GRIME_DUSTY) as f32;
    1.0 + (tuning::FILTHY_WEAR_FACTOR - 1.0) * dirt.clamp(0.0, 1.0)
}

/// Wear from `uses` uses at `factor`: the grime around the object times
/// research's wear rate.
pub fn use_wear(uses: f32, factor: f32) -> f32 {
    uses * tuning::USE_WEAR * factor
}

/// Wear from age over `ticks` at `factor`, as for [`use_wear`].
pub fn age_wear(ticks: u64, factor: f32) -> f32 {
    tuning::AGE_WEAR_PER_DAY * ticks as f32 / TICKS_PER_DAY as f32 * factor
}

/// The chance that one use breaks an object at `wear`.
pub fn break_chance(wear: f32) -> f64 {
    let risky = RISKY_WEAR as f32;
    if wear < risky {
        return 0.0;
    }
    let t = ((wear - risky) / (MAX_WEAR as f32 - risky)).clamp(0.0, 1.0) as f64;
    tuning::BREAK_CHANCE_AT_RISKY
        + (tuning::BREAK_CHANCE_AT_MAX - tuning::BREAK_CHANCE_AT_RISKY) * t
}

/// The chance that a sale counting as `uses` uses breaks an object at
/// `wear`: each whole use rolls once, a part use in proportion.
pub fn break_chance_for(wear: f32, uses: f32) -> f64 {
    let p = break_chance(wear);
    1.0 - (1.0 - p).powf(uses.max(0.0) as f64)
}

/// Whole wear points shown to clients.
pub fn shown(wear: f32) -> u8 {
    wear.clamp(0.0, MAX_WEAR as f32).floor() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_count_items_and_litres() {
        assert_eq!(uses(GoodKind::Drink, 1), 1.0);
        assert_eq!(uses(GoodKind::Food, 3), 3.0);
        assert_eq!(
            uses(GoodKind::Fuel, 400),
            400.0 / tuning::FUEL_LITRES_PER_USE
        );
        assert_eq!(uses(GoodKind::Meal, 2), 2.0);
        assert_eq!(uses(GoodKind::Retail, 1), 1.0);
        assert!(
            tank_uses(400) < uses(GoodKind::Fuel, 400),
            "tanks wear slower than pumps"
        );
    }

    #[test]
    fn grime_speeds_wear() {
        assert_eq!(grime_factor(0.0), 1.0);
        assert_eq!(grime_factor(GRIME_DUSTY as f32), 1.0);
        assert_eq!(
            grime_factor(GRIME_FILTHY as f32),
            tuning::FILTHY_WEAR_FACTOR
        );
        assert_eq!(grime_factor(255.0), tuning::FILTHY_WEAR_FACTOR);
        let middle = grime_factor((GRIME_DUSTY + GRIME_FILTHY) as f32 / 2.0);
        assert!(middle > 1.0 && middle < tuning::FILTHY_WEAR_FACTOR);
        assert_eq!(use_wear(10.0, 2.0), 20.0 * tuning::USE_WEAR);
        let day = age_wear(TICKS_PER_DAY, 1.0);
        assert!((day - tuning::AGE_WEAR_PER_DAY).abs() < 1e-4);
        assert!((age_wear(TICKS_PER_DAY, 2.0) - 2.0 * day).abs() < 1e-4);
    }

    #[test]
    fn breakdown_chance_grows_with_wear() {
        assert_eq!(break_chance(0.0), 0.0);
        assert_eq!(break_chance(RISKY_WEAR as f32 - 0.1), 0.0);
        assert!((break_chance(RISKY_WEAR as f32) - tuning::BREAK_CHANCE_AT_RISKY).abs() < 1e-9);
        assert!((break_chance(MAX_WEAR as f32) - tuning::BREAK_CHANCE_AT_MAX).abs() < 1e-9);
        let mut last = 0.0;
        for wear in RISKY_WEAR..=MAX_WEAR {
            let p = break_chance(wear as f32);
            assert!(p >= last);
            last = p;
        }
        // Two uses are riskier than one, a tenth of a use far less.
        let wear = 80.0;
        assert!(break_chance_for(wear, 2.0) > break_chance(wear));
        assert!(break_chance_for(wear, 0.1) < break_chance(wear) / 5.0);
        assert!((break_chance_for(wear, 1.0) - break_chance(wear)).abs() < 1e-12);
    }

    #[test]
    fn shown_wear_is_whole_and_clamped() {
        assert_eq!(shown(-3.0), 0);
        assert_eq!(shown(41.9), 41);
        assert_eq!(shown(400.0), MAX_WEAR);
    }

    /// A busy cabinet with nobody to service it: sales at `per_day`, on
    /// clean tiles. Returns the mean days until it breaks over many runs.
    fn mean_days_to_break(per_day: u32, factor: f32, seed: u64) -> f64 {
        let mut rng = fastrand::Rng::with_seed(seed);
        let runs = 400;
        let mut total = 0.0;
        for _ in 0..runs {
            let mut wear = 0.0;
            let mut sales = 0u64;
            loop {
                sales += 1;
                let tick = sales * TICKS_PER_DAY / per_day as u64;
                wear += use_wear(1.0, factor) + age_wear(TICKS_PER_DAY / per_day as u64, factor);
                if rng.f64() < break_chance(wear) || wear >= MAX_WEAR as f32 {
                    total += tick as f64 / TICKS_PER_DAY as f64;
                    break;
                }
            }
        }
        total / runs as f64
    }

    /// The tuning target: a busy cabinet breaks within a few game days.
    #[test]
    fn busy_cabinets_break_in_a_few_days() {
        let busy = mean_days_to_break(30, 1.0, 1);
        let quiet = mean_days_to_break(10, 1.0, 2);
        let filthy = mean_days_to_break(30, tuning::FILTHY_WEAR_FACTOR, 3);
        eprintln!("days to break: busy {busy:.2}, quiet {quiet:.2}, busy and filthy {filthy:.2}");
        assert!((1.5..4.0).contains(&busy), "busy cabinet: {busy:.2} days");
        assert!(
            quiet > busy * 1.8,
            "quiet cabinet lasts longer: {quiet:.2} days"
        );
        assert!(filthy < busy * 0.75, "filth hastens it: {filthy:.2} days");
    }
}
