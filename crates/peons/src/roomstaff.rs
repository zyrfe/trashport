//! Room staff: clerks, cooks and researchers, each assigned to one room and
//! working at a post there.
//!
//! # Assignment
//!
//! A clerk, cook or researcher with no room is assigned to the nearest room
//! whose type needs that role, that is missing nothing but its staff, and
//! that has fewer than it needs (`RoomStats::staff_needed`: one per
//! `operated` object if that is more than the type's count)
//! ([`assign_room_staff`], every [`tuning::ASSIGN_INTERVAL_TICKS`]). The
//! player reassigns with `StaffCommand::Assign`, to any room the role can
//! work in ([`can_staff`]: clerks rooms served at a counter, cooks rooms
//! that need a cook or hold a cooker), and clears with
//! `StaffCommand::Unassign`, after which the staff member is left alone
//! until assigned again. An assignment to a room that is deleted or no
//! longer takes the role is dropped. Whenever the number of staff of a
//! room's own role changes, `SetRoomStaff` tells the rooms crate, so its
//! checklist updates ([`report_room_staff`]).
//!
//! # Posts
//!
//! A clerk stands at a counter's `staff` socket and serves whoever is at
//! its customer side. A cook stands at a cooker's `staff` socket (the grill,
//! a noodle counter) and works through the room's meal orders in turn. In a
//! room with a cook and no clerk on duty, the cook walks over to take the
//! order of anyone waiting at the counter, more slowly, and goes back to the
//! grill when there is cooking to do or nobody to serve. A noodle counter is
//! a counter and a cooker at once: the cook there serves and cooks. A clerk
//! arriving at a counter a cook is covering takes it over.
//!
//! A researcher works an `operated` object in a tinker shed, a Tinkering
//! Bench, one to a bench. While one is there the bench carries
//! [`Operated`] ([`mark_operated`]), which the research crate reads to
//! make it faster.
//!
//! # Back kitchens
//!
//! A cook assigned to a back kitchen (a room type with `kitchen_for`) works
//! its cookers for every room it cooks for ([`Rooms::order_rooms`]): the
//! orders taken at the diner next door, oldest first. With no clerk on duty
//! there, the cook comes through to take orders at the diner's counter as
//! above. Cooks in a kitchen work faster the better it is
//! ([`kitchen_speed`]). A kitchen is staff only, but cooks
//! are its own staff, so they can be assigned to it.
//!
//! Staff on a break, walking in, unpaid or let go are not on duty, and a
//! room with nobody on duty is not serving: customers waiting there give
//! up with `Thought::NoStaff`.

use std::collections::{BTreeMap, HashMap};

use bevy::prelude::*;
use content::Pose;
use protocol::clock::GameClock;
use protocol::defs::GameData;
use protocol::jobs::StaffRole;
use protocol::peons::{PeonMotion, PeonStatus};
use protocol::build::PlacedObject;
use protocol::rooms::{Operated, RoomId, RoomProblem, RoomTypeDef, SetRoomStaff};
use rooms::{RoomRecord, Rooms};

use crate::life::RoomLife;
use crate::staff::Staff;
use crate::visit::has_tag;
use crate::{Brain, Commons, Station, Step, Surroundings, Task, Walker, start_walk, tuning, walk};

/// The role a room type needs, if any.
pub fn role_wanted(def: &RoomTypeDef) -> Option<StaffRole> {
    def.staff
        .as_ref()
        .and_then(|need| StaffRole::from_id(&need.role))
}

/// Whether a staff member of `role` can work in `record`.
pub fn can_staff(role: StaffRole, record: &RoomRecord, data: &GameData) -> bool {
    let Some(def) = data.room_type(record.kind()) else {
        return false;
    };
    if role_wanted(def) == Some(role) {
        return true;
    }
    if def.staff_only {
        return false;
    }
    match role {
        StaffRole::Clerk => def.service.iter().any(|tag| tag == tuning::TAG_COUNTER),
        StaffRole::Cook => {
            def.required
                .iter()
                .any(|need| need.tag == tuning::TAG_COOKER)
                || !record.objects_tagged(tuning::TAG_COOKER).is_empty()
        }
        StaffRole::Janitor | StaffRole::Technician | StaffRole::Researcher => false,
    }
}

/// Whether a room would work if it had its staff: everything on its
/// checklist is staff.
fn wants_staff(record: &RoomRecord) -> bool {
    let problems = &record.status().problems;
    !problems.is_empty()
        && problems
            .iter()
            .all(|problem| matches!(problem, RoomProblem::NoStaff { .. }))
}

/// Gives unassigned clerks and cooks the nearest room that needs one.
pub(crate) fn assign_room_staff(
    clock: Res<GameClock>,
    rooms: Option<Res<Rooms>>,
    data: Res<GameData>,
    mut staff: Query<(Entity, &mut Staff, &PeonMotion)>,
) {
    if !clock.tick.is_multiple_of(tuning::ASSIGN_INTERVAL_TICKS) {
        return;
    }
    let Some(rooms) = rooms else {
        return;
    };
    let mut have: HashMap<RoomId, u8> = HashMap::new();
    let mut free: Vec<(crate::StaffId, Entity)> = Vec::new();
    for (entity, member, _) in &staff {
        if !member.role.works_in_rooms() || member.fired {
            continue;
        }
        match member.room {
            Some(room) => {
                let own = rooms
                    .get(room)
                    .and_then(|r| data.room_type(r.kind()))
                    .and_then(role_wanted);
                if own == Some(member.role) {
                    *have.entry(room).or_default() += 1;
                }
            }
            None if !member.hold => free.push((member.id, entity)),
            None => {}
        }
    }
    free.sort();
    for (_, entity) in free {
        let Ok((_, mut member, motion)) = staff.get_mut(entity) else {
            continue;
        };
        let level = (motion.pos.y / protocol::coords::LEVEL_HEIGHT)
            .round()
            .max(0.0) as u8;
        let tile = protocol::coords::TilePos::from_world(motion.pos, level);
        let role = member.role;
        let best = rooms
            .iter()
            .filter(|record| {
                let Some(def) = data.room_type(record.kind()) else {
                    return false;
                };
                role_wanted(def) == Some(role)
                    && wants_staff(record)
                    && have.get(&record.id()).copied().unwrap_or(0) < record.stats().staff_needed
            })
            .min_by(|a, b| {
                a.distance_from(tile)
                    .total_cmp(&b.distance_from(tile))
                    .then(a.id().cmp(&b.id()))
            })
            .map(|record| record.id());
        if let Some(room) = best {
            member.room = Some(room);
            *have.entry(room).or_default() += 1;
            info!(
                "assigned {} {} to room {}",
                role.label(),
                member.id.0,
                room.0
            );
        }
    }
}

/// Drops assignments that no longer hold, and tells the rooms crate how
/// many staff of its own role each room has whenever that changes.
pub(crate) fn report_room_staff(
    rooms: Option<Res<Rooms>>,
    data: Res<GameData>,
    mut life: ResMut<RoomLife>,
    mut staff: Query<&mut Staff>,
    mut reports: MessageWriter<SetRoomStaff>,
) {
    let Some(rooms) = rooms else {
        return;
    };
    let mut counts: BTreeMap<RoomId, u8> = BTreeMap::new();
    for mut member in &mut staff {
        let Some(room) = member.room else {
            continue;
        };
        let record = rooms.get(room);
        let valid = !member.fired && record.is_some_and(|r| can_staff(member.role, r, &data));
        if !valid {
            member.room = None;
            continue;
        }
        let own = record
            .and_then(|r| data.room_type(r.kind()))
            .and_then(role_wanted);
        if own == Some(member.role) {
            *counts.entry(room).or_default() += 1;
        }
    }
    for (&room, &count) in &counts {
        if life.reported.get(&room) != Some(&count) {
            reports.write(SetRoomStaff { room, staff: count });
            life.reported.insert(room, count);
        }
    }
    let gone: Vec<RoomId> = life
        .reported
        .keys()
        .filter(|room| !counts.contains_key(room))
        .copied()
        .collect();
    for room in gone {
        life.reported.remove(&room);
        if rooms.get(room).is_some() {
            reports.write(SetRoomStaff { room, staff: 0 });
        }
    }
}

/// Where staff stand to work an object: its `staff` socket, or just behind
/// it, facing it.
pub fn staff_spot(world: &Surroundings, object: Entity) -> Option<Pose> {
    let placed = world.index.get(object)?;
    world.metas.staff_pose(placed, world.data.object(&placed.def)?)
}

/// The post a room staff member should take in `record`, and its station.
fn choose_post(
    entity: Entity,
    role: StaffRole,
    record: &RoomRecord,
    world: &Surroundings,
    commons: &Commons,
) -> Option<(Entity, Station)> {
    let free = |post: &Entity, displace_cook: bool| {
        !world.is_broken(*post)
            && match commons.claims.posts.get(post) {
                None => true,
                Some(&holder) if holder == entity => true,
                Some(&holder) => {
                    displace_cook
                        && commons.life.counters.get(post).is_some_and(|server| {
                            server.staff == holder && server.role == StaffRole::Cook
                        })
                }
            }
    };
    let pick = |tag: &str, displace: bool| {
        let posts = record.objects_tagged(tag);
        posts
            .iter()
            .find(|post| {
                commons.claims.posts.get(post) == Some(&entity) && !world.is_broken(**post)
            })
            .or_else(|| posts.iter().find(|post| free(post, displace)))
            .copied()
    };
    match role {
        StaffRole::Cook => pick(tuning::TAG_COOKER, false).map(|post| (post, Station::Kitchen)),
        StaffRole::Researcher => {
            let operated = |post: &&Entity| {
                world
                    .index
                    .get(**post)
                    .and_then(|placed| world.data.object(&placed.def))
                    .is_some_and(|def| def.operated)
            };
            let posts = record.objects();
            posts
                .iter()
                .filter(operated)
                .find(|post| {
                    commons.claims.posts.get(post) == Some(&entity) && !world.is_broken(**post)
                })
                .or_else(|| posts.iter().filter(operated).find(|post| free(post, false)))
                .map(|&post| (post, Station::Bench))
        }
        _ => pick(tuning::TAG_COUNTER, true).map(|post| (post, Station::Counter)),
    }
}

/// The room staff planner, once pay, fatigue and arrival are seen to: off
/// to a post in the assigned room, or `None` to wait for work.
pub fn plan(
    entity: Entity,
    walker: &mut Walker,
    motion: &PeonMotion,
    staff: &mut Staff,
    world: &Surroundings,
    commons: &mut Commons,
) -> Option<Task> {
    let room = staff.room?;
    let record = world.rooms?.get(room)?;
    let (post, station) = choose_post(entity, staff.role, record, world, commons)?;
    let spot = staff_spot(world, post)?;
    if !start_walk(walker, motion.pos, spot, false, world) {
        return None;
    }
    commons.claims.posts.insert(post, entity);
    Some(Task::GoPost {
        room,
        post,
        station,
    })
}

/// A counter in `record` with a customer waiting at it and nobody serving.
fn unserved_counter(
    record: &RoomRecord,
    commons: &Commons,
    world: &Surroundings,
) -> Option<Entity> {
    record
        .objects_tagged(tuning::TAG_COUNTER)
        .iter()
        .copied()
        .find(|counter| {
            !world.is_broken(*counter)
                && commons.life.waiting.contains_key(counter)
                && !commons.life.counters.contains_key(counter)
                && !commons.claims.posts.contains_key(counter)
        })
}

/// A counter a cook in `room` could take orders at: in the room itself, or
/// for a back kitchen in a working room it cooks for. Only rooms with no
/// clerk on duty, and only while the cooking is not too far behind.
fn counter_to_cover(room: RoomId, world: &Surroundings, commons: &Commons) -> Option<Entity> {
    let rooms = world.rooms?;
    rooms
        .order_rooms(room)
        .into_iter()
        .filter_map(|id| rooms.get(id))
        .filter(|record| record.id() == room || record.is_working())
        .filter(|record| commons.life.duty(record.id()).clerks == 0)
        .find_map(|record| unserved_counter(record, commons, world))
}

/// The rooms whose orders a cook in `room` works through: those a back
/// kitchen cooks for, or the room itself.
fn order_rooms(room: RoomId, world: &Surroundings) -> Vec<RoomId> {
    world
        .rooms
        .map_or_else(|| vec![room], |rooms| rooms.order_rooms(room))
}

/// How much faster a cook works in `record`: by the quality of a back
/// kitchen, 1 anywhere else.
pub fn kitchen_speed(record: Option<&RoomRecord>, world: &Surroundings) -> f32 {
    let Some(record) = record else {
        return 1.0;
    };
    let kitchen = world
        .data
        .room_type(record.kind())
        .is_some_and(|def| def.is_kitchen());
    if !kitchen {
        return 1.0;
    }
    let points = record.stats().quality.total as f32 - rooms::status::QUALITY_BASE as f32;
    let (slowest, fastest) = tuning::KITCHEN_SPEED_RANGE;
    (1.0 + points * tuning::KITCHEN_SPEED_PER_POINT).clamp(slowest, fastest)
}

/// One tick of a room staff member walking to or working at a post.
pub fn step(
    entity: Entity,
    brain: &mut Brain,
    _status: &mut PeonStatus,
    walker: &mut Walker,
    motion: &mut PeonMotion,
    speed: f32,
    staff: &mut Staff,
    world: &Surroundings,
    commons: &mut Commons,
) {
    let now = world.now;
    let interrupted = staff.fired || staff.is_unpaid();
    match brain.task {
        Task::GoPost {
            room,
            post,
            station,
        } => {
            if interrupted
                || staff.room != Some(room)
                || world.index.get(post).is_none()
                || commons.claims.posts.get(&post) != Some(&entity)
            {
                motion.moving = false;
                brain.set_task(Task::Think, now);
                return;
            }
            match walk(walker, motion, speed, world) {
                Step::Walking => {}
                Step::Arrived => brain.set_task(
                    Task::Serve {
                        room,
                        post,
                        station,
                        quiet: now,
                    },
                    now,
                ),
                Step::NoRoute => brain.set_task(Task::Think, now),
            }
        }
        Task::Serve {
            room,
            post,
            station,
            quiet,
        } => {
            motion.moving = false;
            if interrupted
                || staff.room != Some(room)
                || world.index.get(post).is_none()
                || world.is_broken(post)
                || commons.claims.posts.get(&post) != Some(&entity)
                || staff.fatigue >= tuning::BREAK_FATIGUE
            {
                brain.set_task(Task::Think, now);
                return;
            }
            if let Some(spot) = staff_spot(world, post) {
                motion.heading = spot.yaw;
            }
            let record = world.rooms.and_then(|rooms| rooms.get(room));
            let mut busy = false;
            let orders = order_rooms(room, world);
            let pending = commons.life.pending_in(&orders);
            match station {
                Station::Kitchen => {
                    let counter_here = has_tag(world, post, tuning::TAG_COUNTER);
                    // With no clerk, take the next order if the kitchen is
                    // not too far behind.
                    if staff.role == StaffRole::Cook
                        && !counter_here
                        && pending < tuning::COOK_MAX_PENDING
                        && let Some(counter) = counter_to_cover(room, world, commons)
                        && let Some(spot) = staff_spot(world, counter)
                        && start_walk(walker, motion.pos, spot, false, world)
                    {
                        commons.claims.posts.remove(&post);
                        commons.claims.posts.insert(counter, entity);
                        brain.set_task(
                            Task::GoPost {
                                room,
                                post: counter,
                                station: Station::Counter,
                            },
                            now,
                        );
                        return;
                    }
                    if pending > 0 {
                        let speed = world.staff_work() * kitchen_speed(record, world);
                        commons.life.cook_in(&orders, speed, now);
                        busy = true;
                    } else if counter_here {
                        busy = commons.life.waiting.contains_key(&post);
                    }
                }
                Station::Bench => {
                    // Tinkering is never done.
                    busy = true;
                }
                Station::Counter => {
                    busy = commons.life.waiting.contains_key(&post);
                    if staff.role == StaffRole::Cook {
                        // The counter may be in the room a back kitchen
                        // cooks for: its clerks are the ones that count.
                        let counter_room = world
                            .rooms
                            .and_then(|rooms| rooms.room_of_object(post))
                            .unwrap_or(room);
                        let clerk_here = commons.life.duty(counter_room).clerks > 0;
                        let behind = pending >= tuning::COOK_MAX_PENDING;
                        let quiet_long =
                            now.saturating_sub(quiet) > tuning::COOK_COUNTER_LINGER_TICKS;
                        if clerk_here || behind || (!busy && (pending > 0 || quiet_long)) {
                            brain.set_task(Task::Think, now);
                            return;
                        }
                    }
                }
            }
            let fatigue = if busy {
                tuning::SERVE_FATIGUE
            } else {
                tuning::IDLE_POST_FATIGUE
            };
            staff.fatigue = (staff.fatigue + fatigue).min(100.0);
            let quiet = if busy { now } else { quiet };
            brain.task = Task::Serve {
                room,
                post,
                station,
                quiet,
            };
        }
        _ => brain.set_task(Task::Think, now),
    }
}

/// Puts [`Operated`] on the objects staff are working this tick, and takes
/// it off the rest.
pub(crate) fn mark_operated(
    mut commands: Commands,
    life: Res<RoomLife>,
    marked: Query<Entity, With<Operated>>,
    objects: Query<(), With<PlacedObject>>,
) {
    for entity in &marked {
        if !life.operated.contains_key(&entity) {
            commands.entity(entity).remove::<Operated>();
        }
    }
    for &object in life.operated.keys() {
        if !marked.contains(object) && objects.contains(object) {
            commands.entity(object).insert(Operated);
        }
    }
}
