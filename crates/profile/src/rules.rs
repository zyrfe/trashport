//! Pure rules: reputation terms, appeal, traffic, objectives, and whether
//! `port_classes.ron` makes sense. No ECS here, so it is easy to test.

use std::collections::BTreeMap;

use protocol::defs::GameData;
use protocol::grime::Cleanliness;
use protocol::profile::{
    AppealSource, ClassRank, Objective, ObjectiveProgress, PortStats, ProfileDefs,
    ReputationSignal, ReputationTerm, TrafficFactors,
};
use protocol::research::{Bonus, Factor, Modifiers};
use protocol::ships::Traffic;
use protocol::wear::WearReport;

use crate::tuning;

/// Good and bad events, fading with time.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Tally {
    pub good: f64,
    pub bad: f64,
}

impl Tally {
    /// Fades both by `ticks` of time with time constant `tau`.
    pub fn decay(&mut self, ticks: u64, tau: f64) {
        let keep = (-(ticks as f64) / tau).exp();
        self.good *= keep;
        self.bad *= keep;
    }

    /// `(good - bad) / (good + bad + prior)`, -1 to 1.
    pub fn score(&self, prior: f64) -> f32 {
        let total = self.good + self.bad + prior;
        if total <= 0.0 {
            return 0.0;
        }
        ((self.good - self.bad) / total).clamp(-1.0, 1.0) as f32
    }
}

/// Adds what happened between two `Traffic` snapshots to a ship tally.
pub fn tally_traffic(tally: &mut Tally, before: &Traffic, now: &Traffic) {
    let delta = |a: u32, b: u32| b.saturating_sub(a) as f64;
    tally.good += delta(before.refuelled, now.refuelled) * tuning::SHIP_SERVED
        + delta(before.short_of_fuel, now.short_of_fuel) * tuning::SHIP_SHORT_GOOD;
    tally.bad += delta(before.short_of_fuel, now.short_of_fuel) * tuning::SHIP_SHORT_BAD
        + delta(before.turned_away, now.turned_away) * tuning::SHIP_TURNED_AWAY
        + delta(before.fuel_too_expensive, now.fuel_too_expensive)
            * tuning::SHIP_FUEL_TOO_EXPENSIVE
        + delta(before.no_fuel, now.no_fuel) * tuning::SHIP_NO_FUEL
        + delta(before.crew_left_behind, now.crew_left_behind) * tuning::SHIP_CREW_LEFT_BEHIND
        + delta(before.passengers_left_behind, now.passengers_left_behind)
            * tuning::SHIP_PASSENGER_LEFT_BEHIND
        + delta(before.recalled, now.recalled) * tuning::SHIP_RECALLED;
}

fn term(signal: ReputationSignal, score: f32, weight: f32, detail: String) -> ReputationTerm {
    let score = score.clamp(-1.0, 1.0);
    ReputationTerm {
        signal,
        present: true,
        score,
        weight,
        points: score * weight,
        detail,
    }
}

/// A term whose signal does not exist in this game.
pub fn absent(signal: ReputationSignal, weight: f32) -> ReputationTerm {
    ReputationTerm {
        signal,
        present: false,
        score: 0.0,
        weight,
        points: 0.0,
        detail: "Not tracked".to_owned(),
    }
}

/// Ship service, from recent visits. Absent without traffic statistics.
pub fn ship_service(tally: Option<&Tally>) -> ReputationTerm {
    let weight = tuning::SHIP_SERVICE_WEIGHT;
    let Some(tally) = tally else {
        return absent(ReputationSignal::ShipService, weight);
    };
    let detail = if tally.good + tally.bad < 0.05 {
        "No ships lately".to_owned()
    } else {
        format!(
            "Lately {:.0} ships served well, {:.0} let down",
            tally.good, tally.bad
        )
    };
    term(
        ReputationSignal::ShipService,
        tally.score(tuning::SHIP_PRIOR),
        weight,
        detail,
    )
}

/// Customer mood, from recent satisfied thoughts and complaints.
pub fn customer_mood(tally: &Tally) -> ReputationTerm {
    let detail = if tally.good + tally.bad < 0.05 {
        "No customers lately".to_owned()
    } else {
        format!(
            "Lately {:.0} happy customers, {:.0} complaints",
            tally.good, tally.bad
        )
    };
    term(
        ReputationSignal::CustomerMood,
        tally.score(tuning::CUSTOMER_PRIOR),
        tuning::CUSTOMER_MOOD_WEIGHT,
        detail,
    )
}

/// Cleanliness, from the grime crate's rating. Absent without one; neutral
/// while there is no surface to get dirty.
pub fn cleanliness(rating: Option<&Cleanliness>) -> ReputationTerm {
    let weight = tuning::CLEANLINESS_WEIGHT;
    let Some(c) = rating else {
        return absent(ReputationSignal::Cleanliness, weight);
    };
    if c.surface_tiles == 0 {
        return term(
            ReputationSignal::Cleanliness,
            0.0,
            weight,
            "Nothing to clean yet".to_owned(),
        );
    }
    let score = (c.rating as f32 - tuning::CLEANLINESS_NEUTRAL) / tuning::CLEANLINESS_SPAN;
    term(
        ReputationSignal::Cleanliness,
        score,
        weight,
        format!("Rated {}: {}", c.rating, c.label()),
    )
}

/// Breakdowns: only ever takes away. Absent unless objects wear.
pub fn breakdowns(report: Option<&WearReport>, broken: u32) -> ReputationTerm {
    let weight = tuning::BREAKDOWNS_WEIGHT;
    let Some(report) = report else {
        return absent(ReputationSignal::Breakdowns, weight);
    };
    let total = report.objects.max(broken).max(1);
    let fraction = broken as f32 / total as f32;
    let score = -(fraction / tuning::BROKEN_FRACTION_WORST).min(1.0);
    let detail = if broken == 0 {
        "Everything works".to_owned()
    } else {
        format!("{broken} of {total} out of order")
    };
    term(ReputationSignal::Breakdowns, score, weight, detail)
}

/// Pests: discovered nests only ever take away. Absent unless there are pests.
pub fn pests(present: bool, nests_found: u32) -> ReputationTerm {
    let weight = tuning::PESTS_WEIGHT;
    if !present {
        return absent(ReputationSignal::Pests, weight);
    }
    let score = -(nests_found as f32 / tuning::NESTS_WORST).min(1.0);
    let detail = match nests_found {
        0 => "No nests found".to_owned(),
        1 => "1 nest found".to_owned(),
        n => format!("{n} nests found"),
    };
    term(ReputationSignal::Pests, score, weight, detail)
}

/// Flat research bonuses. Its weight is the bonus itself, its score 1.
pub fn research(bonus: f32) -> ReputationTerm {
    if bonus == 0.0 {
        let mut none = absent(ReputationSignal::Research, 0.0);
        none.detail = "No research bonus".to_owned();
        return none;
    }
    ReputationTerm {
        signal: ReputationSignal::Research,
        present: true,
        score: 1.0_f32.copysign(bonus),
        weight: bonus.abs(),
        points: bonus,
        detail: format!("{bonus:+.0} from research"),
    }
}

/// The base plus every term's points, 0 to 100.
pub fn reputation_target(terms: &[ReputationTerm]) -> f32 {
    let points: f32 = terms.iter().map(|t| t.points).sum();
    (tuning::BASE_REPUTATION + points).clamp(0.0, 100.0)
}

/// Reputation after `ticks` of drifting toward `target`.
pub fn approach(reputation: f32, target: f32, ticks: u64) -> f32 {
    let closed = 1.0 - (-(ticks as f64) / tuning::REPUTATION_TAU_TICKS).exp();
    (reputation + (target - reputation) * closed as f32).clamp(0.0, 100.0)
}

/// The port's appeal from built objects, by id with counts, times research
/// plus research bonuses. Returns the total and the sources.
pub fn appeal(
    defs: &ProfileDefs,
    objects: &BTreeMap<String, u32>,
    modifiers: &Modifiers,
) -> (f32, Vec<AppealSource>) {
    let sources: Vec<AppealSource> = objects
        .iter()
        .filter_map(|(object, &count)| {
            let value = defs.appeal_of(object);
            (value != 0.0 && count > 0).then(|| AppealSource {
                object: object.clone(),
                count,
                appeal: defs.appeal_of_many(value, count),
            })
        })
        .collect();
    let raw: f32 = sources.iter().map(|s| s.appeal).sum();
    let total = raw * modifiers.get(Factor::Appeal) + modifiers.get(Bonus::Appeal);
    (total.max(0.0), sources)
}

/// What traffic is multiplied by, and why.
pub fn traffic(
    class_multiplier: f32,
    appeal: f32,
    reputation: f32,
    research: f32,
) -> TrafficFactors {
    let appeal = appeal.max(0.0);
    TrafficFactors {
        class: class_multiplier,
        appeal: 1.0 + tuning::APPEAL_TRAFFIC_MAX * appeal / (appeal + tuning::APPEAL_TRAFFIC_HALF),
        reputation: tuning::REPUTATION_TRAFFIC_MIN
            + (tuning::REPUTATION_TRAFFIC_MAX - tuning::REPUTATION_TRAFFIC_MIN)
                * (reputation / 100.0).clamp(0.0, 1.0),
        research,
    }
}

/// What objectives are judged on.
pub struct Judged<'a> {
    pub stats: &'a PortStats,
    pub reputation: f32,
    pub appeal: f32,
    /// Completed research projects, by id.
    pub completed: &'a [String],
}

/// Progress on one objective.
pub fn evaluate(objective: &Objective, judged: &Judged) -> ObjectiveProgress {
    let stats = judged.stats;
    let current = match objective {
        Objective::ShipsServed(_) => stats.ships_served as f32,
        Objective::Reputation(_) => judged.reputation,
        Objective::Appeal(_) => judged.appeal,
        Objective::LandingPads(_) => stats.landing_pads as f32,
        Objective::Staff(_) => stats.staff as f32,
        Objective::CashEarned(_) => stats.cash_earned.as_credits_f64() as f32,
        Objective::Installed { object, .. } => {
            stats.objects.get(object).copied().unwrap_or(0) as f32
        }
        Objective::Research(id) => {
            if judged.completed.iter().any(|done| done == id) {
                1.0
            } else {
                0.0
            }
        }
        Objective::ResearchCount(_) => judged.completed.len() as f32,
        Objective::WorkingRooms { kind, .. } => {
            stats.working_rooms.get(kind).copied().unwrap_or(0) as f32
        }
    };
    let target = objective.target();
    ObjectiveProgress {
        objective: objective.clone(),
        current,
        target,
        met: current + 1e-4 >= target,
    }
}

/// Progress toward `next`, or nothing if there is no such class.
pub fn objectives_toward(
    defs: &ProfileDefs,
    next: ClassRank,
    judged: &Judged,
) -> Vec<ObjectiveProgress> {
    defs.class(next).map_or_else(Vec::new, |class| {
        class
            .objectives
            .iter()
            .map(|objective| evaluate(objective, judged))
            .collect()
    })
}

/// Checks `port_classes.ron` against the other data: classes exist with
/// unique ids and sane rewards; objectives, unlocks and appeal name known
/// objects and projects; and every objective can be met with what is
/// researchable before its class, so every class can be reached.
pub fn validate(data: &GameData) -> Result<(), String> {
    let defs = &data.profile;
    if defs.classes.is_empty() {
        return Err("port_classes.ron needs at least one class".into());
    }
    if defs.classes.len() > u8::MAX as usize {
        return Err("at most 255 port classes".into());
    }
    if !(0.0..1.0).contains(&defs.appeal_falloff) {
        return Err("appeal_falloff must be at least 0 and below 1".into());
    }
    for (object, value) in &defs.appeal {
        if data.object(object).is_none() {
            return Err(format!("appeal lists unknown object `{object}`"));
        }
        if !value.is_finite() {
            return Err(format!("appeal of `{object}` is not a number"));
        }
    }
    let mut ids = std::collections::BTreeSet::new();
    for (rank, class) in defs.classes.iter().enumerate() {
        let id = &class.id;
        if !ids.insert(id.as_str()) {
            return Err(format!("duplicate port class id `{id}`"));
        }
        let rewards = &class.rewards;
        if !(rewards.traffic_multiplier.is_finite() && rewards.traffic_multiplier > 0.0) {
            return Err(format!("class `{id}` needs a traffic_multiplier above 0"));
        }
        if rewards.grant.is_negative() {
            return Err(format!("class `{id}` has a negative grant"));
        }
        for object in &rewards.unlock_objects {
            if data.object(object).is_none() {
                return Err(format!("class `{id}` unlocks unknown object `{object}`"));
            }
        }
        for room in &rewards.unlock_rooms {
            if data.room_type(room).is_none() {
                return Err(format!("class `{id}` unlocks unknown room type `{room}`"));
            }
        }
        // What can be researched before reaching this class.
        let researchable = |p: &protocol::research::ProjectDef| {
            !p.planned && defs.rank_of(&p.class).is_some_and(|c| c.index() < rank)
        };
        for objective in &class.objectives {
            match objective {
                Objective::Installed { object, .. } if data.object(object).is_none() => {
                    return Err(format!("class `{id}` wants unknown object `{object}`"));
                }
                Objective::Research(project) => match data.research.project(project) {
                    None => {
                        return Err(format!("class `{id}` wants unknown project `{project}`"));
                    }
                    Some(p) if !researchable(p) => {
                        return Err(format!(
                            "class `{id}` wants project `{project}`, which cannot be \
                             researched before it"
                        ));
                    }
                    _ => {}
                },
                Objective::ResearchCount(n) => {
                    let available = data
                        .research
                        .projects
                        .iter()
                        .filter(|p| researchable(p))
                        .count();
                    if *n as usize > available {
                        return Err(format!(
                            "class `{id}` wants {n} projects done, but only {available} can be \
                             researched before it"
                        ));
                    }
                }
                Objective::WorkingRooms { kind, .. } => {
                    if data.room_type(kind).is_none() {
                        return Err(format!("class `{id}` wants unknown room type `{kind}`"));
                    }
                    // The type must be open before the class: no rule, a
                    // lower class, or a project researchable below it.
                    let open = research::rules::room_rule(data, kind).is_none_or(|rule| {
                        rule.class.is_some_and(|c| c.index() < rank)
                            || rule.projects.iter().any(|p| {
                                data.research.project(p).is_some_and(&researchable)
                            })
                    });
                    if !open {
                        return Err(format!(
                            "class `{id}` wants working rooms of type `{kind}`, which cannot \
                             be designated before it"
                        ));
                    }
                }
                Objective::Reputation(x) if !(0.0..=100.0).contains(x) => {
                    return Err(format!(
                        "class `{id}` wants reputation {x}, outside 0 to 100"
                    ));
                }
                _ => {}
            }
        }
    }
    Ok(())
}
