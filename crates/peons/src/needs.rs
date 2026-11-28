//! Visitors' needs and how their visit is going.
//!
//! # Needs
//!
//! Six needs run 0 (content) to 100 (desperate): thirst, hunger, toilet,
//! rest, fun and shopping. A visitor goes looking for something at
//! [`tuning::NEED_THRESHOLD`]. Crew arrive thirsty and hungry by species and
//! barely want anything else; passengers have eaten aboard and arrive with a
//! spread of everything ([`arrival_needs`]). Every need grows while ashore
//! at the species' `growth` rate from `species.ron` for passengers; crew on
//! their quick stop grow at [`tuning::CREW_GROWTH`] of it, and the leisure
//! needs at [`tuning::CREW_LEISURE_GROWTH`] ([`grow`]). Growth
//! is applied every [`tuning::NEED_GROWTH_INTERVAL`] ticks, staggered so
//! not everyone changes on the same tick.
//!
//! # Satisfaction
//!
//! Every visitor carries a running satisfaction, published in
//! `PeonStatus::satisfaction`: it starts at [`tuning::SATISFACTION_START`]
//! and each [`Feeling`] moves it by [`Feeling::points`].

use protocol::peons::{Need, NeedGrowth, Needs, Thought};

use crate::tuning;

/// Something that happened to a visitor that changes how the visit is going.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Feeling {
    /// Bought what they wanted.
    Bought,
    /// Served within [`tuning::QUICK_SERVICE_TICKS`] of joining the line.
    ServedQuickly,
    /// Waited in line longer than [`tuning::LONG_WAIT_TICKS`].
    LongWait,
    /// Finished a visit to a room of quality [`tuning::NICE_ROOM_QUALITY`] or more.
    NiceRoom,
    /// Finished a visit to a room below [`tuning::SHABBY_ROOM_QUALITY`].
    ShabbyRoom,
    /// Ate a meal seated in a good diner.
    GreatMeal,
    /// Used the loo, had a sit, had some fun.
    Relieved,
    /// Nobody was serving.
    NoStaff,
    /// Every seat was taken.
    NowhereToSit,
    /// Walked through filth or past a nest.
    Filth,
    /// Needed the loo and found none.
    NoToilet,
    TooExpensive,
    SoldOut,
    CannotReach,
    /// What they came to use was out of order, or the room stopped working.
    Broken,
}

impl Feeling {
    pub const COUNT: usize = 15;

    pub const ALL: [Feeling; Feeling::COUNT] = [
        Feeling::Bought,
        Feeling::ServedQuickly,
        Feeling::LongWait,
        Feeling::NiceRoom,
        Feeling::ShabbyRoom,
        Feeling::GreatMeal,
        Feeling::Relieved,
        Feeling::NoStaff,
        Feeling::NowhereToSit,
        Feeling::Filth,
        Feeling::NoToilet,
        Feeling::TooExpensive,
        Feeling::SoldOut,
        Feeling::CannotReach,
        Feeling::Broken,
    ];

    pub fn index(self) -> usize {
        Feeling::ALL.iter().position(|&f| f == self).unwrap_or(0)
    }

    /// How much it moves satisfaction, out of 100.
    pub fn points(self) -> f32 {
        match self {
            Feeling::Bought => 5.0,
            Feeling::ServedQuickly => 4.0,
            Feeling::LongWait => -6.0,
            Feeling::NiceRoom => 4.0,
            Feeling::ShabbyRoom => -4.0,
            Feeling::GreatMeal => 10.0,
            Feeling::Relieved => 3.0,
            Feeling::NoStaff => -8.0,
            Feeling::NowhereToSit => -6.0,
            Feeling::Filth => -4.0,
            Feeling::NoToilet => -12.0,
            Feeling::TooExpensive => -5.0,
            Feeling::SoldOut => -5.0,
            Feeling::CannotReach => -5.0,
            Feeling::Broken => -4.0,
        }
    }
}

/// A visitor's running satisfaction and what made it. Server only.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Mood {
    /// 0 to 100.
    pub satisfaction: f32,
    /// How many times each feeling happened, indexed like [`Feeling::ALL`].
    pub felt: [u16; Feeling::COUNT],
}

impl Default for Mood {
    fn default() -> Self {
        Self {
            satisfaction: tuning::SATISFACTION_START,
            felt: [0; Feeling::COUNT],
        }
    }
}

impl Mood {
    pub fn feel(&mut self, feeling: Feeling) {
        self.satisfaction = (self.satisfaction + feeling.points()).clamp(0.0, 100.0);
        let count = &mut self.felt[feeling.index()];
        *count = count.saturating_add(1);
    }

    /// Times `feeling` happened.
    pub fn felt(&self, feeling: Feeling) -> u16 {
        self.felt[feeling.index()]
    }

    /// Satisfaction rounded for `PeonStatus`.
    pub fn published(&self) -> u8 {
        self.satisfaction.round().clamp(0.0, 100.0) as u8
    }
}

/// The thought bubble for setting off to satisfy `need`, if it has one.
pub fn need_thought(need: Need) -> Option<Thought> {
    match need {
        Need::Thirst => Some(Thought::Thirsty),
        Need::Hunger => Some(Thought::Hungry),
        Need::Toilet => Some(Thought::NeedsToilet),
        Need::Rest => Some(Thought::Tired),
        Need::Fun => Some(Thought::Bored),
        Need::Shopping => None,
    }
}

/// What kind of visitor, for needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visitor {
    Crew,
    Passenger,
}

/// A visitor's growth rates in points per tick, from the species' rates.
pub fn growth_per_tick(species: &NeedGrowth, visitor: Visitor) -> [f32; Need::COUNT] {
    Need::ALL.map(|need| {
        let leisure = matches!(need, Need::Rest | Need::Fun | Need::Shopping);
        let factor = match visitor {
            Visitor::Crew if leisure => tuning::CREW_LEISURE_GROWTH,
            Visitor::Crew => tuning::CREW_GROWTH,
            Visitor::Passenger => 1.0,
        };
        species.get(need).max(0.0) * factor / tuning::TICKS_PER_GAME_HOUR
    })
}

/// Needs on arrival: the species' typical thirst and hunger varied by
/// [`tuning::NEED_SPREAD`], less [`tuning::PASSENGER_FED`] for passengers,
/// and the rest from the visitor kind's ranges in [`tuning`].
pub fn arrival_needs(rng: &mut fastrand::Rng, thirst: u8, hunger: u8, visitor: Visitor) -> Needs {
    let spread = tuning::NEED_SPREAD as i32;
    let fed = match visitor {
        Visitor::Crew => 0,
        Visitor::Passenger => tuning::PASSENGER_FED as i32,
    };
    let mut vary =
        |typical: u8| (typical as i32 - fed + rng.i32(-spread..=spread)).clamp(0, 100) as u8;
    let thirst = vary(thirst);
    let hunger = vary(hunger);
    let mut range = |(low, high): (u8, u8)| rng.u8(low..=high.max(low));
    match visitor {
        Visitor::Crew => Needs {
            thirst,
            hunger,
            toilet: range((0, tuning::CREW_TOILET_ARRIVAL)),
            rest: range((0, tuning::CREW_LEISURE_ARRIVAL)),
            fun: range((0, tuning::CREW_LEISURE_ARRIVAL)),
            shopping: range((0, tuning::CREW_LEISURE_ARRIVAL)),
        },
        Visitor::Passenger => Needs {
            thirst,
            hunger,
            toilet: range(tuning::PASSENGER_TOILET),
            rest: range(tuning::PASSENGER_REST),
            fun: range(tuning::PASSENGER_FUN),
            shopping: range(tuning::PASSENGER_SHOPPING),
        },
    }
}

/// Grows `needs` by `ticks` ticks at `rates` (points per tick), carrying
/// fractions of a point in `carry`. `except` is a need being seen to right
/// now, which does not grow. Returns whether any need changed.
pub fn grow(
    needs: &mut Needs,
    carry: &mut [f32; Need::COUNT],
    rates: &[f32; Need::COUNT],
    ticks: u64,
    except: Option<Need>,
) -> bool {
    let mut changed = false;
    for need in Need::ALL {
        if Some(need) == except {
            continue;
        }
        let i = need.index();
        carry[i] += rates[i] * ticks as f32;
        let whole = carry[i].floor();
        if whole >= 1.0 {
            carry[i] -= whole;
            let level = needs.get(need);
            let next = (level as f32 + whole).min(100.0) as u8;
            if next != level {
                needs.set(need, next);
                changed = true;
            }
        }
    }
    changed
}

/// The needs at or above the threshold, most pressing first.
pub fn pressing(needs: &Needs) -> Vec<Need> {
    let mut list: Vec<Need> = Need::ALL
        .into_iter()
        .filter(|&need| needs.get(need) >= tuning::NEED_THRESHOLD)
        .collect();
    list.sort_by_key(|&need| (std::cmp::Reverse(needs.get(need)), need.index()));
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needs_grow_at_species_rates_and_crew_barely_want_leisure() {
        let rates = NeedGrowth {
            thirst: 15.0,
            hunger: 0.0,
            toilet: 30.0,
            rest: 15.0,
            fun: 15.0,
            shopping: 15.0,
        };
        let crew = growth_per_tick(&rates, Visitor::Crew);
        let passenger = growth_per_tick(&rates, Visitor::Passenger);
        assert!(
            (passenger[Need::Thirst.index()] - 0.1).abs() < 1e-6,
            "15 an hour"
        );
        for need in [Need::Thirst, Need::Toilet] {
            let i = need.index();
            assert!((crew[i] - passenger[i] * tuning::CREW_GROWTH).abs() < 1e-6);
        }
        for need in [Need::Rest, Need::Fun, Need::Shopping] {
            let i = need.index();
            assert!((crew[i] - passenger[i] * tuning::CREW_LEISURE_GROWTH).abs() < 1e-6);
        }
        // An hour of growth in two halves adds up, fractions carried over.
        let mut needs = Needs::default();
        let mut carry = [0.0; Need::COUNT];
        for _ in 0..10 {
            grow(&mut needs, &mut carry, &passenger, 15, None);
        }
        assert_eq!(needs.thirst, 15);
        assert_eq!(needs.toilet, 30);
        assert_eq!(needs.hunger, 0);
        // What is being seen to does not grow, and nothing passes 100.
        let mut full = Needs {
            toilet: 99,
            ..Needs::default()
        };
        grow(&mut full, &mut carry, &passenger, 1500, Some(Need::Thirst));
        assert_eq!((full.toilet, full.thirst), (100, 0));
    }

    #[test]
    fn passengers_arrive_wanting_more_than_crew() {
        let mut rng = fastrand::Rng::with_seed(7);
        let mut crew_leisure = 0u32;
        let mut passenger_leisure = 0u32;
        let mut crew_thirst = 0u32;
        let mut passenger_thirst = 0u32;
        for _ in 0..200 {
            let crew = arrival_needs(&mut rng, 80, 80, Visitor::Crew);
            let passenger = arrival_needs(&mut rng, 80, 80, Visitor::Passenger);
            crew_leisure += (crew.rest + crew.fun + crew.shopping) as u32;
            passenger_leisure += (passenger.rest + passenger.fun + passenger.shopping) as u32;
            crew_thirst += crew.thirst as u32;
            passenger_thirst += passenger.thirst as u32;
            assert!(crew.shopping <= tuning::CREW_LEISURE_ARRIVAL);
        }
        assert!(passenger_leisure > crew_leisure * 3);
        assert!(
            crew_thirst > passenger_thirst,
            "passengers ate and drank aboard"
        );
    }

    #[test]
    fn satisfaction_moves_by_each_feeling() {
        for feeling in Feeling::ALL {
            let mut mood = Mood::default();
            mood.feel(feeling);
            let moved = mood.satisfaction - tuning::SATISFACTION_START;
            assert_eq!(moved, feeling.points(), "{feeling:?}");
            assert_eq!(mood.felt(feeling), 1);
            let good = matches!(
                feeling,
                Feeling::Bought
                    | Feeling::ServedQuickly
                    | Feeling::NiceRoom
                    | Feeling::GreatMeal
                    | Feeling::Relieved
            );
            assert_eq!(moved > 0.0, good, "{feeling:?}");
        }
        let mut mood = Mood::default();
        for _ in 0..30 {
            mood.feel(Feeling::NoToilet);
        }
        assert_eq!(mood.published(), 0, "never below 0");
        for _ in 0..30 {
            mood.feel(Feeling::GreatMeal);
        }
        assert_eq!(mood.published(), 100, "never above 100");
    }

    #[test]
    fn the_most_pressing_need_comes_first() {
        let needs = Needs {
            thirst: 50,
            hunger: 90,
            toilet: 70,
            rest: 10,
            fun: 45,
            shopping: 44,
        };
        assert_eq!(
            pressing(&needs),
            [Need::Hunger, Need::Toilet, Need::Thirst, Need::Fun]
        );
    }
}
