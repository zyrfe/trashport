//! How visitors (ship crew and passengers) decide what to do next.
//!
//! [`plan`] goes: back to the ship if called or the layover is over; else
//! the most pressing need ([`crate::needs::pressing`]) that has not been
//! given up on, at the best place for it; else, for crew, one rest or stroll
//! and then home, and for passengers a stroll or a wait near where their
//! group went, until they have nothing left they want.
//!
//! # Choosing a place
//!
//! For one need [`choose`] weighs every working room that serves it against
//! the loose objects outside rooms (a drinks cabinet on the apron, a bench).
//! A room's score is its straight-line distance in metres, plus a penalty in
//! proportion to how busy it is (customers already there for the need
//! against its capacity for it, with a larger one when full), less a bonus
//! for its quality and for being where the visitor's group has just gone.
//! Rooms that cannot serve now are skipped, remembering why (sold out,
//! nobody on duty, out of order, no way in) for the thought if nothing else
//! will do. Only the working rooms of that need are looked at, and only when
//! a visitor thinks, which is spread over ticks
//! ([`tuning::THINKS_PER_TICK`]). A loose object's score is the length of
//! the route to it plus its line.
//!
//! Objects inside a room whose type serves the need are only used through
//! the room (a cabinet in a snack bar is sold over its counter), and nothing
//! in a staff-only room is used by visitors.
//!
//! # In a hurry
//!
//! Crew of a ship on a refuelling stop are in for a quick drink or snack
//! (`Brain::quick`): no cooked meal, no shop, no lounge, no games; a bench
//! outside will do. Anyone due to start back for the ship within
//! [`tuning::MEAL_TIME_TICKS`] has a snack rather than a meal
//! (`Brain::hurried`). A visitor who finds every line for a need too long
//! does something else and comes back to it, rather than giving it up.

use bevy::prelude::*;
use content::Pose;
use protocol::economy::{GoodKind, Stock};
use protocol::peons::{Need, PeonMotion, PeonStatus, Thought};
use protocol::rooms::RoomNeed;
use rooms::RoomRecord;

use crate::life::GroupChoice;
use crate::needs::{self, Feeling, Visitor};
use crate::visit::{self, Failure, Refusal};
use crate::{
    Brain, Commons, ShopSearch, Surroundings, Task, WalkGoal, Walker, find_seat,
    go_home, set_thought, start_walk, tuning, wander_spot,
};

/// The good a loose object must sell for `need`, if it is bought.
pub fn loose_kind(need: Need) -> Option<GoodKind> {
    match need {
        Need::Thirst => Some(GoodKind::Drink),
        Need::Hunger => Some(GoodKind::Food),
        Need::Shopping => Some(GoodKind::Retail),
        _ => None,
    }
}

/// Whether `object` stands in a room that takes customers for `need`
/// through its own visit, or in a staff-only room: either way not loose.
pub fn in_serving_room(world: &Surroundings, object: Entity, need: RoomNeed) -> bool {
    let Some(rooms) = world.rooms else {
        return false;
    };
    let Some(record) = rooms.room_of_object(object).and_then(|id| rooms.get(id)) else {
        return false;
    };
    let staff_only = world
        .data
        .room_type(record.kind())
        .is_some_and(|def| def.staff_only);
    staff_only || record.serves(need) || (need == RoomNeed::Fun && record.serves(RoomNeed::Rest))
}

/// The nearest free loose object with `tag`, by straight line, that a
/// walker on `start` can reach.
fn loose_object(
    world: &Surroundings,
    commons: &Commons,
    from: Vec3,
    start: protocol::coords::TilePos,
    tag: &str,
    need: RoomNeed,
    tried: &[Entity],
) -> Option<(Entity, Pose, f32)> {
    let mut best: Option<(f32, build::ObjectKey, Entity, Pose)> = None;
    for (entity, placed) in world.index.iter() {
        if !world
            .data
            .object(&placed.def)
            .is_some_and(|def| def.has_tag(tag))
            || world.is_broken(entity)
            || commons.claims.uses.contains_key(&entity)
            || tried.contains(&entity)
            || in_serving_room(world, entity, need)
        {
            continue;
        }
        let pose = world.use_spot(placed);
        let distance = pose.pos.distance(from);
        let key = build::ObjectKey::of(placed);
        if best.is_some_and(|(d, k, ..)| (distance, key) >= (d, k)) {
            continue;
        }
        let Some(tile) = world.goal_tile(pose.pos, placed.origin.level) else {
            continue;
        };
        if world.nav.reachable(start, tile) {
            best = Some((distance, key, entity, pose));
        }
    }
    best.map(|(distance, _, entity, pose)| (entity, pose, distance))
}

/// Why nothing was found, most telling first.
fn worse(a: Option<Failure>, b: Failure) -> Option<Failure> {
    let rank = |f: &Failure| match f.thought {
        Some(Thought::OutOfStock) => 0,
        Some(Thought::NoStaff) => 1,
        Some(Thought::TooExpensive) => 2,
        Some(Thought::QueueTooLong) => 3,
        Some(Thought::Broken) => 4,
        Some(Thought::CannotReach) => 5,
        _ => 6,
    };
    match a {
        Some(a) if rank(&a) <= rank(&b) => Some(a),
        _ => Some(b),
    }
}

/// The thought when nothing at all serves `need`.
fn nothing_for(need: Need) -> Failure {
    match need {
        Need::Toilet => Failure::new(Thought::NeedsToilet, Feeling::NoToilet),
        Need::Fun => Failure {
            thought: Some(Thought::Bored),
            feeling: None,
        },
        Need::Rest => Failure {
            thought: Some(Thought::Tired),
            feeling: None,
        },
        Need::Thirst | Need::Hunger => Failure {
            thought: Some(Thought::CannotReach),
            feeling: Some(Feeling::CannotReach),
        },
        Need::Shopping => Failure {
            thought: None,
            feeling: None,
        },
    }
}

/// Score of a room for `need`: lower is better. See the module docs.
pub fn room_score(
    commons: &Commons,
    record: &RoomRecord,
    need: Need,
    from: protocol::coords::TilePos,
    group: Option<u32>,
) -> f32 {
    let capacity = visit::capacity(record, need).max(1) as f32;
    let occupants = commons.life.occupants(record.id(), need) as f32;
    let busy = if occupants >= capacity {
        tuning::FULL_ROOM_METRES
    } else {
        tuning::BUSY_ROOM_METRES * occupants / capacity
    };
    let quality = tuning::QUALITY_METRES * (record.stats().quality.total as f32 - 50.0) / 50.0;
    let follows = group
        .and_then(|group| commons.life.groups.get(&group))
        .is_some_and(|choice| choice.room == record.id() && occupants < capacity);
    let group = if follows { tuning::GROUP_METRES } else { 0.0 };
    record.distance_from(from) + busy - quality - group
}

/// Picks and starts the best way to see to `need`. See the module docs.
pub fn choose(
    entity: Entity,
    need: Need,
    brain: &mut Brain,
    walker: &mut Walker,
    motion: &PeonMotion,
    world: &Surroundings,
    stocks: &Query<&mut Stock>,
    commons: &mut Commons,
) -> Result<Task, Failure> {
    const NO_ROUTE: Failure = Failure::new(Thought::CannotReach, Feeling::CannotReach);
    // Crew on a refuelling stop have no time to shop or play.
    if brain.quick && matches!(need, Need::Shopping | Need::Fun) {
        return Err(Failure {
            thought: None,
            feeling: None,
        });
    }
    let Some(start) = world.walkable_near(motion.pos) else {
        return Err(NO_ROUTE);
    };
    let here = world.tile_at(motion.pos);
    let mut why: Option<Failure> = None;
    // Something was passed over for having been tried already: with nothing
    // else, that is no news, not "can't get there".
    let mut tried_before = false;

    // Rooms.
    let mut best: Option<(f32, &RoomRecord)> = None;
    if let Some(rooms) = world.rooms {
        let mut candidates: Vec<&RoomRecord> = rooms.working(need.room_need()).collect();
        if need == Need::Fun {
            candidates.extend(rooms.working(RoomNeed::Rest));
        }
        for record in candidates {
            if world
                .data
                .room_type(record.kind())
                .is_some_and(|def| def.staff_only)
            {
                continue;
            }
            if brain.tried.contains(&record.entity()) {
                tried_before = true;
                continue;
            }
            // Crew on a refuelling stop do not sit in a lounge.
            if brain.quick && need == Need::Rest {
                continue;
            }
            match visit::offers_to(
                world,
                commons,
                record,
                need,
                brain.hurried(world.now),
                stocks,
            ) {
                Ok(()) => {}
                Err(Refusal::NotOffered) => continue,
                Err(Refusal::SoldOut) => {
                    why = worse(why, Failure::new(Thought::OutOfStock, Feeling::SoldOut));
                    continue;
                }
                Err(Refusal::NoStaff) => {
                    why = worse(why, Failure::new(Thought::NoStaff, Feeling::NoStaff));
                    continue;
                }
                Err(Refusal::Broken) => {
                    why = worse(why, Failure::new(Thought::Broken, Feeling::Broken));
                    continue;
                }
                Err(Refusal::LineFull) => {
                    why = worse(
                        why,
                        Failure {
                            thought: Some(Thought::QueueTooLong),
                            feeling: None,
                        },
                    );
                    continue;
                }
            }
            if !visit::room_reachable(world, record, start) {
                why = worse(why, NO_ROUTE);
                continue;
            }
            let score = room_score(commons, record, need, here, brain.group);
            if best.is_none_or(|(s, r)| (score, record.id()) < (s, r.id())) {
                best = Some((score, record));
            }
        }
    }

    // Loose objects.
    enum Loose {
        Shop(ShopSearch),
        Use(Entity, Pose),
        Seat(Entity, usize, Pose),
    }
    let mut loose: Option<(f32, Loose)> = None;
    match need {
        Need::Thirst | Need::Hunger | Need::Shopping => {
            let kind = loose_kind(need).unwrap_or(GoodKind::Food);
            match crate::find_shop_with_lines(world, stocks, motion.pos, kind, &brain.tried, Some(commons.claims)) {
                found @ ShopSearch::Found { .. } => {
                    let ShopSearch::Found {
                        object, ref route, ..
                    } = found
                    else {
                        unreachable!()
                    };
                    let score = route.path.len() as f32
                        + commons.claims.line_len(object) as f32 * tuning::LOOSE_LINE_METRES;
                    loose = Some((score, Loose::Shop(found)));
                }
                ShopSearch::LineFull => {
                    why = worse(why, Failure::new(Thought::QueueTooLong, Feeling::LongWait));
                }
                ShopSearch::SoldOut => {
                    why = worse(why, Failure::new(Thought::OutOfStock, Feeling::SoldOut))
                }
                ShopSearch::OutOfOrder => {
                    why = worse(why, Failure::new(Thought::Broken, Feeling::Broken))
                }
                ShopSearch::Unreachable
                    if world
                        .rooms
                        .is_none_or(|r| r.working_count(need.room_need()) == 0) =>
                {
                    // Nothing sells it anywhere that can be walked to.
                    if loose_kind(need).is_some_and(|k| k != GoodKind::Retail) {
                        why = worse(why, NO_ROUTE);
                    }
                }
                ShopSearch::AllTried => tried_before = true,
                ShopSearch::Unreachable => {}
            }
        }
        Need::Toilet | Need::Fun => {
            let tag = if need == Need::Toilet {
                tuning::TAG_TOILET
            } else {
                tuning::TAG_FUN
            };
            if let Some((object, pose, distance)) = loose_object(
                world,
                commons,
                motion.pos,
                start,
                tag,
                need.room_need(),
                &brain.tried,
            ) {
                loose = Some((distance, Loose::Use(object, pose)));
            }
        }
        Need::Rest => {
            if let Some((object, seat, pose)) = find_seat(world, commons.claims, motion.pos, true) {
                loose = Some((
                    pose.pos.distance(motion.pos),
                    Loose::Seat(object, seat, pose),
                ));
            }
        }
    }

    let room_first = match (&best, &loose) {
        (Some((room, _)), Some((object, _))) => room <= object,
        (Some(_), None) => true,
        _ => false,
    };
    if room_first && let Some((_, record)) = best {
        match visit::begin(entity, record, need, walker, motion, world, commons) {
            Ok(task) => {
                commons.life.stats.kind_mut(record.kind()).visits += 1;
                if let Some(group) = brain.group {
                    commons.life.groups.insert(
                        group,
                        GroupChoice {
                            need,
                            room: record.id(),
                            at: world.now,
                        },
                    );
                }
                return Ok(task);
            }
            Err(failure) => {
                brain.tried.push(record.entity());
                if loose.is_none() {
                    return Err(failure);
                }
                why = worse(why, failure);
            }
        }
    }
    match loose {
        Some((
            _,
            Loose::Shop(ShopSearch::Found {
                object,
                socket,
                route,
                tile,
            }),
        )) => {
            *walker = Walker::following(
                route,
                motion.pos,
                WalkGoal {
                    tile,
                    spot: socket,
                    keep_height: false,
                    straight: false,
                },
                world.nav.revision(),
            );
            commons.life.stats.kind_mut("").visits += 1;
            Ok(Task::GoShop {
                object,
                need,
                socket,
            })
        }
        Some((_, Loose::Use(object, pose))) => {
            let task =
                visit::begin_loose(entity, object, pose, need, walker, motion, world, commons)?;
            commons.life.stats.kind_mut("").visits += 1;
            Ok(task)
        }
        Some((_, Loose::Seat(object, seat, pose))) => {
            if !start_walk(walker, motion.pos, pose, true, world) {
                return Err(NO_ROUTE);
            }
            commons.life.stats.kind_mut("").visits += 1;
            Ok(Task::GoRest { object, seat })
        }
        Some((_, Loose::Shop(_))) | None => Err(why.unwrap_or_else(|| {
            if tried_before {
                Failure {
                    thought: None,
                    feeling: None,
                }
            } else {
                nothing_for(need)
            }
        })),
    }
}

/// The visitor planner: picks a crew member's or passenger's next task.
pub fn plan(
    entity: Entity,
    visitor: Visitor,
    brain: &mut Brain,
    status: &mut PeonStatus,
    walker: &mut Walker,
    motion: &PeonMotion,
    world: &Surroundings,
    stocks: &Query<&mut Stock>,
    commons: &mut Commons,
) -> Task {
    let now = world.now;
    if brain.recalled || brain.leave_at.is_some_and(|at| now >= at) {
        return go_home(walker, motion, brain.home, world);
    }
    // On a long layover, what was found wanting is worth trying again.
    if visitor == Visitor::Passenger
        && now.saturating_sub(brain.memory_since) > tuning::ATTEMPT_MEMORY_TICKS
    {
        brain.memory_since = now;
        brain.attempts = [0; Need::COUNT];
        brain.tried.clear();
    }
    let pressing = needs::pressing(&status.needs);
    for &need in &pressing {
        if brain.attempts[need.index()] >= tuning::MAX_ATTEMPTS {
            continue;
        }
        match choose(entity, need, brain, walker, motion, world, stocks, commons) {
            Ok(task) => {
                if let Some(thought) = needs::need_thought(need) {
                    set_thought(status, thought, now);
                }
                return task;
            }
            Err(failure) => {
                if let Some(thought) = failure.thought {
                    set_thought(status, thought, now);
                }
                if let Some(feeling) = failure.feeling {
                    brain.mood.feel(feeling);
                }
                // Every line for it was too long: find something else to
                // do and come back after it, rather than give it up.
                let come_back = failure.thought == Some(Thought::QueueTooLong);
                if !come_back {
                    brain.attempts[need.index()] = tuning::MAX_ATTEMPTS;
                }
            }
        }
    }
    match visitor {
        Visitor::Crew => crate::crew_leisure(brain, walker, motion, world, commons),
        Visitor::Passenger => idle(brain, walker, motion, world, commons, pressing.is_empty()),
    }
}

/// A passenger with nothing pressing: waits near where its group went, or
/// strolls; after [`tuning::PASSENGER_IDLE_ROUNDS`] of that, heads back.
fn idle(
    brain: &mut Brain,
    walker: &mut Walker,
    motion: &PeonMotion,
    world: &Surroundings,
    commons: &mut Commons,
    content: bool,
) -> Task {
    if content {
        brain.idle_rounds = brain.idle_rounds.saturating_add(1);
    }
    if brain.idle_rounds > tuning::PASSENGER_IDLE_ROUNDS {
        return go_home(walker, motion, brain.home, world);
    }
    let rng = &mut *commons.rng;
    let friends = brain
        .group
        .and_then(|group| commons.life.groups.get(&group))
        .and_then(|choice| world.rooms?.get(choice.room))
        .and_then(|record| record.entrances().first().copied());
    if let Some(entrance) = friends {
        let tiles: Vec<_> = entrance.outside_tiles().collect();
        if let Some(&tile) = rng.choice(tiles.iter()) {
            let step = entrance.side.step();
            let out = Vec3::new(step.x as f32, 0.0, step.y as f32);
            let jitter = Vec3::new(rng.f32() - 0.5, 0.0, rng.f32() - 0.5) * 0.6;
            let spot = Pose::new(
                tile.center() + out * 0.8 + jitter,
                content::yaw_towards(-out),
            );
            if start_walk(walker, motion.pos, spot, false, world) {
                return Task::Wander;
            }
        }
    }
    if let Some(spot) = wander_spot(world, rng, motion.pos)
        && start_walk(walker, motion.pos, spot, false, world)
    {
        return Task::Wander;
    }
    let (low, high) = tuning::LOITER_TICKS;
    Task::Loiter {
        until: world.now + rng.u64(low..=high.max(low)),
    }
}
