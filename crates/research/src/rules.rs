//! Pure rules: what a project's status is, what is locked, what completed
//! research grants, how many points benches make, and whether `research.ron`
//! makes sense. No ECS here, so it is easy to test.

use std::collections::{BTreeMap, BTreeSet};

use protocol::defs::GameData;
use protocol::profile::ClassRank;
use protocol::research::{
    Effect, Funding, Modifiers, ObjectLock, ObjectUnlocks, PortCapabilities, ProjectDef,
    ProjectStatus, RoomLock, RoomUnlocks,
};

use crate::tuning;

/// Whether a project can be researched by a port of `class` that has
/// completed the projects `done` says.
pub fn project_status(
    data: &GameData,
    project: &ProjectDef,
    done: &impl Fn(&str) -> bool,
    class: ClassRank,
) -> ProjectStatus {
    if done(&project.id) {
        return ProjectStatus::Completed;
    }
    if project.planned {
        return ProjectStatus::Planned;
    }
    let needs = data
        .profile
        .rank_of(&project.class)
        .unwrap_or(ClassRank(u8::MAX));
    if needs > class {
        return ProjectStatus::NeedsClass(needs);
    }
    let missing: Vec<String> = project
        .requires
        .iter()
        .filter(|id| !done(id))
        .cloned()
        .collect();
    if !missing.is_empty() {
        return ProjectStatus::NeedsPrerequisites(missing);
    }
    ProjectStatus::Available
}

/// Every project's status, by id.
pub fn statuses(
    data: &GameData,
    done: &impl Fn(&str) -> bool,
    class: ClassRank,
) -> BTreeMap<String, ProjectStatus> {
    data.research
        .projects
        .iter()
        .map(|p| (p.id.clone(), project_status(data, p, done, class)))
        .collect()
}

/// The rule for building `object`, if it has one: the non-planned projects
/// that unlock it and the lowest class above the first that does. Objects
/// no rule mentions have none and are always buildable.
pub fn object_rule(data: &GameData, object: &str) -> Option<ObjectLock> {
    let projects: Vec<String> = data
        .research
        .unlocking(object)
        .map(|p| p.id.clone())
        .collect();
    let class = data
        .profile
        .classes
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, class)| class.rewards.unlock_objects.iter().any(|o| o == object))
        .map(|(i, _)| ClassRank(i as u8));
    (!projects.is_empty() || class.is_some()).then_some(ObjectLock { projects, class })
}

/// What it still takes to build `object`, or `None` if it can be built.
pub fn object_lock(
    data: &GameData,
    object: &str,
    done: &impl Fn(&str) -> bool,
    class: ClassRank,
) -> Option<ObjectLock> {
    let rule = object_rule(data, object)?;
    let by_project = rule.projects.iter().any(|id| done(id));
    let by_class = rule.class.is_some_and(|needs| class >= needs);
    (!by_project && !by_class).then_some(rule)
}

/// Which objects can be built.
pub fn object_unlocks(
    data: &GameData,
    done: &impl Fn(&str) -> bool,
    class: ClassRank,
) -> ObjectUnlocks {
    let mut unlocks = ObjectUnlocks::default();
    for def in &data.objects {
        match object_lock(data, &def.id, done, class) {
            Some(lock) => {
                unlocks.locked.insert(def.id.clone(), lock);
            }
            None => {
                unlocks.unlocked.insert(def.id.clone());
            }
        }
    }
    unlocks
}

/// The rule for designating the room type `room`, if it has one: the
/// non-planned projects that unlock it and the lowest class above the first
/// that does. Types no rule mentions are always available.
pub fn room_rule(data: &GameData, room: &str) -> Option<RoomLock> {
    let projects: Vec<String> = data
        .research
        .unlocking_room(room)
        .map(|p| p.id.clone())
        .collect();
    let class = data
        .profile
        .classes
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, class)| class.rewards.unlock_rooms.iter().any(|r| r == room))
        .map(|(i, _)| ClassRank(i as u8));
    (!projects.is_empty() || class.is_some()).then_some(RoomLock { projects, class })
}

/// What it still takes to designate a room of type `room`, or `None` if it
/// can be.
pub fn room_lock(
    data: &GameData,
    room: &str,
    done: &impl Fn(&str) -> bool,
    class: ClassRank,
) -> Option<RoomLock> {
    let rule = room_rule(data, room)?;
    let by_project = rule.projects.iter().any(|id| done(id));
    let by_class = rule.class.is_some_and(|needs| class >= needs);
    (!by_project && !by_class).then_some(rule)
}

/// Which room types can be designated.
pub fn room_unlocks(data: &GameData, done: &impl Fn(&str) -> bool, class: ClassRank) -> RoomUnlocks {
    let mut unlocks = RoomUnlocks::default();
    for def in &data.rooms {
        match room_lock(data, &def.id, done, class) {
            Some(lock) => {
                unlocks.locked.insert(def.id.clone(), lock);
            }
            None => {
                unlocks.unlocked.insert(def.id.clone());
            }
        }
    }
    unlocks
}

/// Quality points completed research gives each room type, by type id.
/// Types no project touches are absent.
pub fn room_quality(data: &GameData, done: &impl Fn(&str) -> bool) -> BTreeMap<String, i16> {
    let mut points: BTreeMap<String, i16> = BTreeMap::new();
    for project in data
        .research
        .projects
        .iter()
        .filter(|p| !p.planned && done(&p.id))
    {
        for effect in &project.effects {
            if let Effect::RoomQuality(room, add) = effect {
                let total = points.entry(room.clone()).or_default();
                *total = total.saturating_add(*add);
            }
        }
    }
    points
}

/// The modifiers and capabilities granted by the completed projects, applied
/// in `research.ron` order so the result never depends on completion order.
/// Planned projects grant nothing.
pub fn granted(data: &GameData, done: &impl Fn(&str) -> bool) -> (Modifiers, PortCapabilities) {
    let mut modifiers = Modifiers::default();
    let mut capabilities = PortCapabilities::default();
    for project in data
        .research
        .projects
        .iter()
        .filter(|p| !p.planned && done(&p.id))
    {
        for effect in &project.effects {
            modifiers.apply(effect);
            if let Effect::Capability(flag) = effect {
                capabilities.flags.insert(*flag);
            }
        }
    }
    (modifiers, capabilities)
}

/// How fast one bench works: 1, or faster with a researcher at it.
pub fn bench_speed(staffed: bool) -> f32 {
    if staffed {
        tuning::STAFFED_BENCH_FACTOR
    } else {
        1.0
    }
}

/// Points per game day made by benches working at `speeds` with `funding`,
/// times `research_speed`. The fastest bench counts in full and each next
/// one [`tuning::BENCH_FALLOFF`] times the one before.
pub fn points_per_day(funding: Funding, speeds: &[f32], research_speed: f32) -> f32 {
    let mut speeds = speeds.to_vec();
    speeds.sort_by(|a, b| b.total_cmp(a));
    let mut weight = 1.0;
    let mut benches = 0.0;
    for speed in speeds {
        benches += speed * weight;
        weight *= tuning::BENCH_FALLOFF;
    }
    tuning::points_per_bench_day(funding) * benches * research_speed
}

/// Checks `research.ron` against the other data: unique ids, known
/// classes, prerequisites and objects, no cycles, no researchable project
/// that depends on a planned one, sensible numbers. Every non-planned
/// project is then reachable.
pub fn validate(data: &GameData) -> Result<(), String> {
    let projects = &data.research.projects;
    let mut ids = BTreeSet::new();
    for p in projects {
        if !ids.insert(p.id.as_str()) {
            return Err(format!("duplicate project id `{}`", p.id));
        }
    }
    for p in projects {
        let id = &p.id;
        if p.cost == 0 {
            return Err(format!("project `{id}` costs no points"));
        }
        let Some(class) = data.profile.rank_of(&p.class) else {
            return Err(format!("project `{id}` needs unknown class `{}`", p.class));
        };
        for req in &p.requires {
            let Some(prereq) = data.research.project(req) else {
                return Err(format!("project `{id}` requires unknown project `{req}`"));
            };
            if req == id {
                return Err(format!("project `{id}` requires itself"));
            }
            if prereq.planned && !p.planned {
                return Err(format!(
                    "project `{id}` can be researched but requires planned project `{req}`"
                ));
            }
            if data
                .profile
                .rank_of(&prereq.class)
                .is_some_and(|c| c > class)
            {
                return Err(format!(
                    "project `{id}` requires `{req}`, which needs a higher class"
                ));
            }
        }
        for effect in &p.effects {
            match effect {
                Effect::Unlock(object) if !p.planned && data.object(object).is_none() => {
                    return Err(format!("project `{id}` unlocks unknown object `{object}`"));
                }
                Effect::UnlockRoom(room) | Effect::RoomQuality(room, _)
                    if !p.planned && data.room_type(room).is_none() =>
                {
                    return Err(format!("project `{id}` names unknown room type `{room}`"));
                }
                Effect::Factor(key, by) if !(by.is_finite() && *by > 0.0) => {
                    return Err(format!(
                        "project `{id}` multiplies {key:?} by {by}; factors must be above 0"
                    ));
                }
                Effect::Bonus(key, add) if !add.is_finite() => {
                    return Err(format!("project `{id}` adds {add} to {key:?}"));
                }
                _ => {}
            }
        }
    }
    // Cycles: depth-first, marking projects on the current path.
    fn visit<'a>(
        data: &'a GameData,
        id: &'a str,
        path: &mut Vec<&'a str>,
        finished: &mut BTreeSet<&'a str>,
    ) -> Result<(), String> {
        if finished.contains(id) {
            return Ok(());
        }
        if path.contains(&id) {
            path.push(id);
            return Err(format!(
                "research prerequisites loop: {}",
                path.join(" -> ")
            ));
        }
        path.push(id);
        if let Some(p) = data.research.project(id) {
            for req in &p.requires {
                visit(data, req, path, finished)?;
            }
        }
        path.pop();
        finished.insert(id);
        Ok(())
    }
    let mut finished = BTreeSet::new();
    for p in projects {
        visit(data, &p.id, &mut Vec::new(), &mut finished)?;
    }
    Ok(())
}
