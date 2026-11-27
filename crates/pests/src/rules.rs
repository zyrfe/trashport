//! The pests' rules as plain functions over plain numbers, so they can be
//! tested and tuned without a world.

use protocol::pests::{PestFood, PestGrowth};

use crate::tuning;

/// Mess and stock in one part of a nest's reach.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mess {
    /// Grime per tile, for every tile with grime on it.
    pub grime: Vec<u8>,
    /// Pieces of litter on the ground.
    pub litter: u32,
    /// How full each bin is, 0 to 1.
    pub bins: Vec<f32>,
    /// Edible units on each shelf.
    pub shelves: Vec<u32>,
}

/// What lies within a nest's food radius, gathered from the world. Each
/// food behaviour reads the parts it cares about.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FoodSurvey {
    /// Outside rooms that hold food.
    pub open: Mess,
    /// Inside rooms that hold food: diners, snack bars, rooms with shelves
    /// of what the pest eats. Richer pickings.
    pub food_rooms: Mess,
}

impl FoodSurvey {
    /// A survey of mess outside any food room.
    pub fn open(mess: Mess) -> Self {
        Self {
            open: mess,
            food_rooms: Mess::default(),
        }
    }
}

/// The food in a survey, in critters' worth times `food_per_critter`.
pub fn food_in(food: &PestFood, survey: &FoodSurvey) -> f32 {
    match food {
        PestFood::Scavenger { food_room, .. } => {
            mess_food(food, &survey.open) + food_room * mess_food(food, &survey.food_rooms)
        }
    }
}

fn mess_food(food: &PestFood, mess: &Mess) -> f32 {
    match food {
        PestFood::Scavenger {
            grime,
            grime_floor,
            litter,
            bin_overfull,
            bin,
            stock,
            stock_cap,
            ..
        } => {
            let grime_points: u32 = mess
                .grime
                .iter()
                .map(|&g| g.saturating_sub(*grime_floor) as u32)
                .sum();
            let bins: f32 = mess
                .bins
                .iter()
                .map(|&fill| {
                    let over = (fill - bin_overfull) / (1.0 - bin_overfull).max(0.01);
                    over.clamp(0.0, 1.0) * bin
                })
                .sum();
            let shelves: f32 = mess
                .shelves
                .iter()
                .map(|&units| (units as f32 * stock).min(*stock_cap))
                .sum();
            grime_points as f32 * grime + mess.litter as f32 * litter + bins + shelves
        }
    }
}

/// How many critters `food` supports: none below
/// [`tuning::VIABLE_CRITTERS`], and never more than the pest's maximum.
pub fn supported(food: f32, growth: &PestGrowth) -> f32 {
    let critters = food / growth.food_per_critter.max(0.001);
    if critters < tuning::VIABLE_CRITTERS {
        return 0.0;
    }
    critters.min(growth.max_population as f32)
}

/// A population `days` later, growing towards `supported` or starving down
/// to it.
///
/// Below what the food supports it grows logistically at `growth.per_day`
/// times `growth_factor` (traps lower it). Above, the excess dies off at
/// `growth.starve_per_day`, and at least [`tuning::STARVE_MIN_PER_DAY`]
/// critters a day, never below `supported`.
pub fn grow(pop: f32, supported: f32, growth: &PestGrowth, growth_factor: f32, days: f32) -> f32 {
    let cap = supported.min(growth.max_population as f32).max(0.0);
    if pop <= 0.0 {
        return 0.0;
    }
    if pop < cap {
        let rate = growth.per_day * growth_factor.max(0.0);
        if rate <= 0.0 {
            return pop;
        }
        // The exact logistic step, stable for any step length.
        cap / (1.0 + (cap - pop) / pop * (-rate * days).exp())
    } else {
        let excess = pop - cap;
        let decayed =
            excess * (-growth.starve_per_day * days).exp() - tuning::STARVE_MIN_PER_DAY * days;
        cap + decayed.max(0.0)
    }
}

/// The chance that something with `per_hour` chance each hour happens at
/// least once in `hours` hours.
pub fn chance_over(per_hour: f32, hours: f32) -> f64 {
    1.0 - (1.0 - per_hour.clamp(0.0, 1.0) as f64).powf(hours.max(0.0) as f64)
}

/// A chance scaled by research's pest growth factor, kept within 0..1.
pub fn scaled_chance(chance: f32, factor: f32) -> f32 {
    (chance * factor.max(0.0)).clamp(0.0, 1.0)
}

/// The priority of the job to clear a nest of `population`.
pub fn clear_priority(population: u16) -> u8 {
    let steps = population / tuning::CLEAR_PRIORITY_STEP.max(1);
    (tuning::CLEAR_PRIORITY as u16 + steps).min(tuning::CLEAR_PRIORITY_MAX as u16) as u8
}

/// Whole units owed after adding `per_day * days` to `owed`. Returns the
/// whole part and leaves the fraction in `owed`.
pub fn take_whole(owed: &mut f32, per_day: f32, days: f32) -> u32 {
    *owed += (per_day * days).max(0.0);
    let whole = owed.floor();
    *owed -= whole;
    whole as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::economy::GoodKind;

    fn scavenger() -> PestFood {
        PestFood::Scavenger {
            radius: 4,
            grime: 0.01,
            grime_floor: 40,
            litter: 1.0,
            bin_overfull: 0.75,
            bin: 10.0,
            stock: 0.1,
            stock_cap: 3.0,
            eats: vec![GoodKind::Food, GoodKind::Drink],
            food_room: 1.5,
        }
    }

    fn growth() -> PestGrowth {
        PestGrowth {
            food_per_critter: 1.0,
            per_day: 1.5,
            starve_per_day: 0.8,
            max_population: 120,
        }
    }

    #[test]
    fn food_counts_mess_above_the_floor() {
        let food = scavenger();
        assert_eq!(food_in(&food, &FoodSurvey::default()), 0.0);
        // Light dust is not food; only grime above the floor counts.
        let dusty = FoodSurvey::open(Mess {
            grime: vec![40; 81],
            ..Mess::default()
        });
        assert_eq!(food_in(&food, &dusty), 0.0);
        let grimy = FoodSurvey::open(Mess {
            grime: vec![140; 10],
            ..Mess::default()
        });
        assert!((food_in(&food, &grimy) - 10.0).abs() < 1e-4);
        let litter = FoodSurvey::open(Mess {
            litter: 7,
            ..Mess::default()
        });
        assert_eq!(food_in(&food, &litter), 7.0);
        // The same litter in a diner is richer.
        let in_a_diner = FoodSurvey {
            food_rooms: litter.open.clone(),
            ..FoodSurvey::default()
        };
        assert!((food_in(&food, &in_a_diner) - 7.0 * 1.5).abs() < 1e-4);
    }

    #[test]
    fn only_overfull_bins_and_a_little_stock_are_food() {
        let food = scavenger();
        let bins = FoodSurvey::open(Mess {
            bins: vec![0.5, 0.75, 1.0, 0.875],
            ..Mess::default()
        });
        // Half full and three quarters are nothing; full is all of `bin`.
        assert!((food_in(&food, &bins) - 15.0).abs() < 1e-4);
        let shelves = FoodSurvey::open(Mess {
            shelves: vec![36, 10, 0],
            ..Mess::default()
        });
        // 36 units are capped at 3, 10 units are 1.
        assert!((food_in(&food, &shelves) - 4.0).abs() < 1e-4);
    }

    #[test]
    fn growth_is_logistic_towards_the_food() {
        let growth = growth();
        let mut pop = 3.0;
        let mut days = Vec::new();
        for _ in 0..4 {
            pop = grow(pop, 60.0, &growth, 1.0, 1.0);
            days.push(pop);
        }
        // About 11, 31, 49, 56: fast in the middle, levelling off.
        assert!((10.0..13.0).contains(&days[0]), "{days:?}");
        assert!((28.0..34.0).contains(&days[1]), "{days:?}");
        assert!(days[3] < 60.0 && days[3] > 54.0, "{days:?}");
        // Small steps agree with one big step.
        let mut stepped = 3.0;
        for _ in 0..144 {
            stepped = grow(stepped, 60.0, &growth, 1.0, 1.0 / 144.0);
        }
        assert!((stepped - days[0]).abs() < 0.01);
        // Never past what the food supports, or the cap.
        assert!(grow(59.0, 60.0, &growth, 1.0, 100.0) <= 60.0);
        assert!(grow(100.0, 500.0, &growth, 1.0, 100.0) <= 120.0);
    }

    #[test]
    fn starving_nests_die_out() {
        let growth = growth();
        let mut pop = 50.0;
        let mut day = 0;
        while pop > tuning::DEAD_BELOW {
            pop = grow(pop, 0.0, &growth, 1.0, 0.25);
            day += 1;
            assert!(day < 40, "dies out within ten days");
        }
        // A nest with some food left shrinks to what it supports.
        assert!((grow(50.0, 10.0, &growth, 1.0, 10.0) - 10.0).abs() < 1e-4);
        // Traps slow growth.
        assert!(grow(3.0, 60.0, &growth, 0.4, 1.0) < grow(3.0, 60.0, &growth, 1.0, 1.0));
        assert_eq!(grow(3.0, 60.0, &growth, 0.0, 1.0), 3.0);
    }

    #[test]
    fn crumbs_support_nobody() {
        let growth = growth();
        assert_eq!(supported(tuning::VIABLE_CRITTERS - 0.1, &growth), 0.0);
        assert_eq!(
            supported(tuning::VIABLE_CRITTERS, &growth),
            tuning::VIABLE_CRITTERS
        );
        assert_eq!(supported(1e6, &growth), 120.0);
    }

    #[test]
    fn chances_and_priorities() {
        assert!((chance_over(0.25, 1.0) - 0.25).abs() < 1e-9);
        assert!((chance_over(0.5, 2.0) - 0.75).abs() < 1e-9);
        assert_eq!(chance_over(0.0, 10.0), 0.0);
        assert_eq!(clear_priority(3), tuning::CLEAR_PRIORITY);
        assert!(clear_priority(40) > clear_priority(3));
        assert_eq!(clear_priority(u16::MAX), tuning::CLEAR_PRIORITY_MAX);
        assert_eq!(clear_priority(0), protocol::grime::JobPriority::SOON);
        assert_eq!(
            clear_priority(u16::MAX),
            protocol::grime::JobPriority::CRITICAL
        );
        assert_eq!(scaled_chance(0.25, 0.5), 0.125);
        assert_eq!(scaled_chance(0.75, 2.0), 1.0);
        let mut owed = 0.0;
        assert_eq!(take_whole(&mut owed, 2.5, 1.0), 2);
        assert_eq!(take_whole(&mut owed, 2.5, 1.0), 3);
        assert!(owed.abs() < 1e-6);
    }
}
