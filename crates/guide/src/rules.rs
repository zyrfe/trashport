//! Pure rules: judging conditions, resolving pointers, and whether
//! `guide.ron` makes sense. No ECS here, so it is easy to test.

use std::collections::{BTreeMap, BTreeSet};

use protocol::coords::TilePos;
use protocol::defs::GameData;
use protocol::economy::{GoodKind, Ledger, PortSettings, Stock};
use protocol::grime::Cleanliness;
use protocol::guide::{
    GuideCondition, GuideDefs, GuidePointer, ObjectSelector, PointerDef, StepProgress,
};
use protocol::peons::StaffRoster;
use protocol::profile::{Objective, PortProfile};
use protocol::research::{Funding, ResearchState};
use protocol::ships::Traffic;

/// One placed object, as conditions and pointers see it.
#[derive(Clone, Debug, PartialEq)]
pub struct ObjectFact {
    /// Object id in `objects.ron`.
    pub def: String,
    /// Minimum corner: the tile pointers name.
    pub origin: TilePos,
    pub stock: Option<Stock>,
    pub broken: bool,
    /// Customers can walk to where it is used.
    pub reachable: bool,
}

/// Everything conditions are judged on. Any of it may be missing, as in a
/// test app without some area; a condition on a missing area is not met.
#[derive(Clone, Copy)]
pub struct Facts<'a> {
    pub data: &'a GameData,
    pub now: u64,
    pub profile: Option<&'a PortProfile>,
    pub research: Option<&'a ResearchState>,
    pub ledger: Option<&'a Ledger>,
    pub traffic: Option<&'a Traffic>,
    pub cleanliness: Option<&'a Cleanliness>,
    pub roster: Option<&'a StaffRoster>,
    pub settings: Option<&'a PortSettings>,
    /// Every placed object, by where it stands (level, row, column).
    pub objects: &'a [ObjectFact],
}

/// What judging a condition found.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Judgement {
    pub met: bool,
    /// Where it stands, when it is countable.
    pub progress: Option<StepProgress>,
}

impl Judgement {
    fn flag(met: bool) -> Self {
        Self {
            met,
            progress: None,
        }
    }

    /// `current` of `target`, met when reached. Progress is shown only for
    /// targets above one: "1 of 1" says nothing a tick box does not.
    fn count(current: f32, target: f32) -> Self {
        Self {
            met: current + 1e-4 >= target,
            progress: (target > 1.0).then_some(StepProgress {
                current: current.min(target),
                target,
            }),
        }
    }
}

/// Stock slots of goods of `kind`, over every object.
fn slots_of<'a>(
    facts: &'a Facts,
    kind: GoodKind,
) -> impl Iterator<Item = &'a protocol::economy::StockSlot> + 'a {
    let data = facts.data;
    facts
        .objects
        .iter()
        .filter_map(|o| o.stock.as_ref())
        .flat_map(|stock| stock.slots.iter())
        .filter(move |slot| data.good(&slot.good).is_some_and(|g| g.kind == kind))
}

/// Judges `condition`. `activated` is the tick its step became active.
pub fn judge(condition: &GuideCondition, facts: &Facts, activated: Option<u64>) -> Judgement {
    match condition {
        GuideCondition::Objective(objective) => {
            let (Some(profile), research) = (facts.profile, facts.research) else {
                return Judgement::flag(false);
            };
            let completed: &[String] = research.map_or(&[], |r| r.completed.as_slice());
            let progress = profile::rules::evaluate(
                objective,
                &profile::rules::Judged {
                    stats: &profile.stats,
                    reputation: profile.reputation,
                    appeal: profile.appeal,
                    completed,
                },
            );
            let countable = !matches!(objective, Objective::Research(_));
            Judgement {
                met: progress.met,
                progress: (countable && progress.target > 1.0).then_some(StepProgress {
                    current: progress.current.min(progress.target),
                    target: progress.target,
                }),
            }
        }
        GuideCondition::Stocked { kind, units } => {
            let most = slots_of(facts, *kind).map(|s| s.units).max().unwrap_or(0);
            Judgement::count(most as f32, *units as f32)
        }
        GuideCondition::AutoRestock(kind) => {
            let mut slots = slots_of(facts, *kind).peekable();
            let any = slots.peek().is_some();
            Judgement::flag(any && slots.all(|s| s.auto_restock))
        }
        GuideCondition::PricedAtMost { kind, factor } => {
            let mut total = 0;
            let mut fair = 0;
            for slot in slots_of(facts, *kind) {
                total += 1;
                let limit = facts
                    .data
                    .good(&slot.good)
                    .map_or(protocol::economy::Money::ZERO, |g| {
                        g.fair_price.scaled(*factor as f64)
                    });
                if slot.price <= limit {
                    fair += 1;
                }
            }
            Judgement {
                met: total > 0 && fair == total,
                progress: (total > 1).then_some(StepProgress {
                    current: fair as f32,
                    target: total as f32,
                }),
            }
        }
        GuideCondition::Sold { kind, units } => {
            let sold: u32 = facts.ledger.map_or(0, |ledger| {
                ledger
                    .all_time
                    .goods
                    .iter()
                    .filter(|g| facts.data.good(&g.good).is_some_and(|d| d.kind == *kind))
                    .map(|g| g.units_sold)
                    .sum()
            });
            Judgement::count(sold as f32, *units as f32)
        }
        GuideCondition::StaffRole { role, count } => {
            let have = facts.roster.map_or(0, |r| r.count(*role));
            Judgement::count(have as f32, *count as f32)
        }
        GuideCondition::NothingBroken => Judgement::flag(facts.objects.iter().all(|o| !o.broken)),
        GuideCondition::Cleanliness(rating) => match facts.cleanliness {
            Some(c) => Judgement {
                met: c.rating >= *rating,
                progress: Some(StepProgress {
                    current: (c.rating as f32).min(*rating as f32),
                    target: *rating as f32,
                }),
            },
            None => Judgement::flag(false),
        },
        GuideCondition::Reachable(object) => {
            let (reached, total) = facts
                .objects
                .iter()
                .filter(|o| &o.def == object)
                .fold((0, 0), |(r, t), o| (r + o.reachable as u32, t + 1));
            Judgement {
                met: total > 0 && reached == total,
                progress: (total > 1).then_some(StepProgress {
                    current: reached as f32,
                    target: total as f32,
                }),
            }
        }
        GuideCondition::Cleared(object) => {
            Judgement::flag(!facts.objects.iter().any(|o| &o.def == object))
        }
        GuideCondition::PortOpen => Judgement::flag(facts.settings.is_some_and(|s| s.open)),
        GuideCondition::ResearchFunded => Judgement::flag(facts.research.is_some_and(|r| {
            r.benches > 0 && r.funding != Funding::Off && !r.unpaid && r.active.is_some()
        })),
        GuideCondition::Class(id) => {
            let rank = facts.data.profile.rank_of(id);
            Judgement::flag(rank.is_some_and(|rank| facts.profile.is_some_and(|p| p.class >= rank)))
        }
        GuideCondition::ShipsWaiting(n) => {
            let waited = facts.traffic.map_or(0, |t| t.turned_away + t.held);
            Judgement::count(waited as f32, *n as f32)
        }
        GuideCondition::ShipsTurnedAway(n) => {
            let away = facts.traffic.map_or(0, |t| t.turned_away);
            Judgement::count(away as f32, *n as f32)
        }
        GuideCondition::DayProfit(money) => {
            let profit = facts
                .ledger
                .filter(|ledger| ledger.day >= 2)
                .map(|ledger| ledger.yesterday.operating_profit());
            match profit {
                Some(profit) => Judgement {
                    met: profit >= *money,
                    progress: None,
                },
                None => Judgement::flag(false),
            }
        }
        GuideCondition::ActiveFor(ticks) => Judgement::flag(
            activated.is_some_and(|since| facts.now.saturating_sub(since) >= *ticks),
        ),
        GuideCondition::All(parts) => {
            let met = parts
                .iter()
                .filter(|part| judge(part, facts, activated).met)
                .count();
            Judgement {
                met: met == parts.len(),
                progress: (parts.len() > 1).then_some(StepProgress {
                    current: met as f32,
                    target: parts.len() as f32,
                }),
            }
        }
        GuideCondition::Any(parts) => {
            Judgement::flag(parts.iter().any(|part| judge(part, facts, activated).met))
        }
    }
}

/// The first object a selector picks, by where objects stand.
pub fn select<'a>(selector: &ObjectSelector, facts: &Facts<'a>) -> Option<&'a ObjectFact> {
    let data = facts.data;
    facts.objects.iter().find(|o| match selector {
        ObjectSelector::Of(id) => &o.def == id,
        ObjectSelector::Reachable(id) => &o.def == id && o.reachable,
        ObjectSelector::Unreachable(id) => &o.def == id && !o.reachable,
        ObjectSelector::Broken => o.broken,
        ObjectSelector::Stocking(kind) => o.stock.as_ref().is_some_and(|stock| {
            stock
                .slots
                .iter()
                .any(|slot| data.good(&slot.good).is_some_and(|g| g.kind == *kind))
        }),
    })
}

/// What a pointer means now.
pub fn resolve(pointer: &PointerDef, facts: &Facts) -> GuidePointer {
    match pointer {
        PointerDef::Nothing => GuidePointer::Nothing,
        PointerDef::Object(selector) => match select(selector, facts) {
            Some(object) => GuidePointer::Object {
                tile: object.origin,
            },
            None => {
                selector
                    .object()
                    .map_or(GuidePointer::Nothing, |id| GuidePointer::ObjectKind {
                        object: id.to_owned(),
                    })
            }
        },
        PointerDef::ObjectKind(id) => GuidePointer::ObjectKind { object: id.clone() },
        PointerDef::Panel(panel) => GuidePointer::Panel(*panel),
        PointerDef::BuildTool(tool) => GuidePointer::BuildTool(tool.clone()),
        PointerDef::Inspector { control, object } => GuidePointer::Inspector {
            control: *control,
            object: object
                .as_ref()
                .and_then(|selector| select(selector, facts))
                .map(|o| o.origin),
        },
    }
}

// ---------------------------------------------------------------------------
// Validation

/// Checks `guide.ron` against the other data: chapters and steps with
/// unique ids, prerequisites that exist and come no later than the step,
/// no circles of prerequisites (a step in one could never open), known
/// scenarios, and conditions and pointers that name known objects, rooms,
/// classes and projects.
pub fn validate(data: &GameData) -> Result<(), String> {
    let defs: &GuideDefs = &data.guide;
    let mut chapters = BTreeSet::new();
    for chapter in &defs.chapters {
        if !chapters.insert(chapter.id.as_str()) {
            return Err(format!("duplicate chapter id `{}`", chapter.id));
        }
    }
    let mut steps = BTreeMap::new();
    for (i, step) in defs.steps.iter().enumerate() {
        if steps.insert(step.id.as_str(), i).is_some() {
            return Err(format!("duplicate step id `{}`", step.id));
        }
    }
    for step in &defs.steps {
        let id = &step.id;
        let chapter = defs
            .chapter_index(&step.chapter)
            .ok_or_else(|| format!("step `{id}` is in unknown chapter `{}`", step.chapter))?;
        if step.title.trim().is_empty() || step.hint.trim().is_empty() {
            return Err(format!("step `{id}` needs a title and a hint"));
        }
        if step.reward.is_negative() {
            return Err(format!("step `{id}` has a negative reward"));
        }
        for scenario in &step.scenarios {
            if data.scenario(scenario).is_none() {
                return Err(format!("step `{id}` names unknown scenario `{scenario}`"));
            }
        }
        for req in &step.requires {
            let Some(&at) = steps.get(req.as_str()) else {
                return Err(format!("step `{id}` requires unknown step `{req}`"));
            };
            let theirs = defs
                .chapter_index(&defs.steps[at].chapter)
                .unwrap_or(usize::MAX);
            if theirs > chapter {
                return Err(format!(
                    "step `{id}` requires `{req}` from a later chapter, so it can never open"
                ));
            }
        }
        check_condition(data, &step.condition).map_err(|e| format!("step `{id}`: {e}"))?;
        if let Some(when) = &step.when {
            check_condition(data, when).map_err(|e| format!("step `{id}` when: {e}"))?;
        }
        check_pointer(data, &step.pointer).map_err(|e| format!("step `{id}` pointer: {e}"))?;
    }
    // A circle of prerequisites never opens.
    for step in &defs.steps {
        let mut seen = BTreeSet::new();
        let mut stack: Vec<&str> = step.requires.iter().map(String::as_str).collect();
        while let Some(req) = stack.pop() {
            if req == step.id {
                return Err(format!(
                    "step `{}` requires itself through its prerequisites, so it can never open",
                    step.id
                ));
            }
            if seen.insert(req)
                && let Some(def) = defs.step(req)
            {
                stack.extend(def.requires.iter().map(String::as_str));
            }
        }
    }
    Ok(())
}

fn check_object(data: &GameData, id: &str) -> Result<(), String> {
    data.object(id)
        .map(|_| ())
        .ok_or_else(|| format!("unknown object `{id}`"))
}

fn check_condition(data: &GameData, condition: &GuideCondition) -> Result<(), String> {
    match condition {
        GuideCondition::Objective(objective) => match objective {
            Objective::Installed { object, .. } => check_object(data, object),
            Objective::Research(project) => match data.research.project(project) {
                None => Err(format!("unknown research project `{project}`")),
                Some(p) if p.planned => Err(format!(
                    "research project `{project}` is coming later and cannot be completed"
                )),
                Some(_) => Ok(()),
            },
            Objective::WorkingRooms { kind, .. } => data
                .room_type(kind)
                .map(|_| ())
                .ok_or_else(|| format!("unknown room type `{kind}`")),
            Objective::Reputation(x) if !(0.0..=100.0).contains(x) => {
                Err(format!("reputation {x} is outside 0 to 100"))
            }
            _ => Ok(()),
        },
        GuideCondition::Reachable(object) | GuideCondition::Cleared(object) => {
            check_object(data, object)
        }
        GuideCondition::Class(id) => data
            .profile
            .rank_of(id)
            .map(|_| ())
            .ok_or_else(|| format!("unknown port class `{id}`")),
        GuideCondition::PricedAtMost { factor, .. } if !(factor.is_finite() && *factor > 0.0) => {
            Err(format!("price factor {factor} must be above 0"))
        }
        GuideCondition::Cleanliness(n) if *n > 100 => Err(format!("cleanliness {n} is above 100")),
        GuideCondition::All(parts) | GuideCondition::Any(parts) => {
            if parts.is_empty() {
                return Err("All and Any need at least one condition".into());
            }
            parts
                .iter()
                .try_for_each(|part| check_condition(data, part))
        }
        _ => Ok(()),
    }
}

fn check_selector(data: &GameData, selector: &ObjectSelector) -> Result<(), String> {
    match selector.object() {
        Some(id) => check_object(data, id),
        None => Ok(()),
    }
}

fn check_pointer(data: &GameData, pointer: &PointerDef) -> Result<(), String> {
    match pointer {
        PointerDef::Object(selector) => check_selector(data, selector),
        PointerDef::ObjectKind(id) => check_object(data, id),
        PointerDef::BuildTool(protocol::guide::BuildTool::Object(id)) => check_object(data, id),
        PointerDef::BuildTool(protocol::guide::BuildTool::Room(kind)) => data
            .room_type(kind)
            .map(|_| ())
            .ok_or_else(|| format!("unknown room type `{kind}`")),
        PointerDef::Inspector {
            object: Some(selector),
            ..
        } => check_selector(data, selector),
        _ => Ok(()),
    }
}
