//! Floor markings and waiting places for shops, counters and restrooms.
//!
//! A painted line begins at the service socket or outside the restroom door.
//! Each tile holds one customer, facing the preceding place. Unmarked shops
//! form an automatic line back from the socket, bending around obstacles.

use std::collections::HashMap;

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use content::{Pose, yaw_towards};
use protocol::build::PlacedObject;
use protocol::coords::TilePos;
use protocol::peons::{MAX_QUEUE_TILES, QueueLanes, QueuePaint};

use crate::{Claims, Surroundings, tuning};

/// The places of the lines worked out this tick, by object.
#[derive(Default, Debug)]
pub struct Lines {
    slots: HashMap<Entity, Vec<Pose>>,
}

impl Lines {
    /// Where place `place` of the line for `object` is: 0 is the `use`
    /// socket. A full line has no spare place.
    pub fn slot(&mut self, world: &Surroundings, object: Entity, place: usize) -> Option<Pose> {
        let slots = self.slots.entry(object).or_insert_with(|| {
            world
                .index
                .get(object)
                .map(|placed| line_slots(world, placed))
                .unwrap_or_default()
        });
        slots.get(place).copied()
    }
}

/// The places of the line for `object`, front first. An automatic line
/// holds up to [`tuning::QUEUE_SLOTS`] customers.
pub fn line_slots(world: &Surroundings, object: &PlacedObject) -> Vec<Pose> {
    let socket = world.use_spot(object);
    let level = object.origin.level;
    let head = TilePos::from_world(socket.pos, level);
    if let Some(slots) = painted_slots(world, head, socket) {
        return slots;
    }
    let mut slots = vec![socket];
    let back = -socket.forward();
    let mut dir = Vec2::new(back.x, back.z).normalize_or(Vec2::Y);
    let mut pos = socket.pos;
    let mut tile = TilePos::from_world(pos, level);
    let turns = [
        0.0,
        std::f32::consts::FRAC_PI_2,
        -std::f32::consts::FRAC_PI_2,
    ];
    while slots.len() < tuning::QUEUE_SLOTS {
        let mut placed = false;
        for turn in turns {
            let d = Vec2::from_angle(turn).rotate(dir);
            // Never double back towards the object.
            if d.dot(Vec2::new(back.x, back.z)) < -0.1 {
                continue;
            }
            let next = pos + Vec3::new(d.x, 0.0, d.y) * tuning::QUEUE_SPACING;
            let next_tile = TilePos::from_world(next, level);
            let open = world.nav.is_walkable(next_tile)
                && (next_tile == tile || world.nav.can_step(tile, next_tile));
            let crowded = slots
                .iter()
                .any(|slot| slot.pos.distance(next) < tuning::QUEUE_SPACING * 0.75);
            if open && !crowded && !object.covers(next_tile) {
                dir = d;
                pos = next;
                tile = next_tile;
                slots.push(Pose::new(pos, yaw_towards(Vec3::new(-d.x, 0.0, -d.y))));
                placed = true;
                break;
            }
        }
        if !placed {
            break;
        }
    }
    slots
}

/// Whether a peon walking to `object` has reached the back of its line and
/// should join it. Painted queues reserve the head on approach and direct
/// subsequent arrivals to their own spot.
pub fn should_join(
    world: &Surroundings,
    lines: &mut Lines,
    claims: &Claims,
    object: Entity,
    peon: Entity,
    pos: Vec3,
) -> bool {
    let len = claims.line_len(object);
    let place = claims.place(object, peon).unwrap_or(len);
    if world.index.get(object).is_some_and(|placed| {
        let head = TilePos::from_world(world.use_spot(placed).pos, placed.origin.level);
        world.lanes.is_some_and(|lanes| lanes.0.contains_key(&head))
    }) {
        return len > 0
            || lines
                .slot(world, object, 0)
                .is_some_and(|spot| spot.pos.distance(pos) <= tuning::QUEUE_DISTANCE);
    }
    if len == 0 {
        return false;
    }
    let near = |slot: Option<Pose>| {
        slot.is_some_and(|slot| {
            Vec2::new(slot.pos.x - pos.x, slot.pos.z - pos.z).length() <= tuning::QUEUE_DISTANCE
        })
    };
    near(lines.slot(world, object, place)) || near(lines.slot(world, object, 0))
}

/// Reconsider only waiting customers. Keep their patience timer and claim a
/// place at the new tail immediately so the next patron sees the longer line.
pub(super) fn switch_line(
    entity: Entity,
    brain: &mut crate::Brain,
    walker: &mut crate::Walker,
    pos: Vec3,
    world: &Surroundings,
    commons: &mut crate::Commons,
    stocks: &Query<&mut protocol::economy::Stock>,
) {
    use crate::{
        Task, WalkGoal, customers,
        visit::{self, Stage, UseKind},
    };
    const RECONSIDER_TICKS: u64 = 30;
    let now = world.now;
    if !(now.wrapping_add(brain.serial)).is_multiple_of(RECONSIDER_TICKS) {
        return;
    }
    let (old, since) = match brain.task {
        Task::Queue { object, since, .. } => (object, since),
        Task::Visit {
            stage: Stage::Line { counter, since },
            ..
        } => (counter, since),
        Task::Visit {
            stage:
                Stage::Wait {
                    line: Some(line),
                    kind: UseKind::Toilet,
                    since,
                },
            ..
        } => (line, since),
        _ => return,
    };
    let Some(ahead) = commons.claims.place(old, entity) else {
        return;
    };
    if ahead < 2 || now.saturating_sub(since) < RECONSIDER_TICKS {
        return;
    }
    let mut candidates = Vec::new();
    match brain.task {
        Task::Queue { need, .. } => {
            let Some(kind) = customers::loose_kind(need) else {
                return;
            };
            for (other, _) in world.index.iter_sorted() {
                if other == old
                    || world.is_broken(other)
                    || brain.tried.contains(&other)
                    || customers::in_serving_room(world, other, need.room_need())
                {
                    continue;
                }
                if !stocks
                    .get(other)
                    .is_ok_and(|stock| economy::has_kind_in_stock(stock, world.data, kind))
                {
                    continue;
                }
                let len = commons.claims.line_len(other);
                if let Some(spot) = commons.lines.slot(world, other, len) {
                    candidates.push((
                        other,
                        len,
                        spot,
                        Task::Queue {
                            object: other,
                            need,
                            since,
                        },
                    ));
                }
            }
        }
        Task::Visit {
            room,
            need,
            stage: Stage::Line { .. },
        } => {
            let Some(record) = world.rooms.and_then(|r| r.get(room)) else {
                return;
            };
            for &other in record.objects_tagged(tuning::TAG_COUNTER) {
                if other == old
                    || !commons.life.counters.contains_key(&other)
                    || world.is_broken(other)
                {
                    continue;
                }
                let len = commons.claims.line_len(other);
                if let Some(spot) = commons.lines.slot(world, other, len) {
                    candidates.push((
                        other,
                        len,
                        spot,
                        Task::Visit {
                            room,
                            need,
                            stage: Stage::Line {
                                counter: other,
                                since,
                            },
                        },
                    ));
                }
            }
        }
        Task::Visit { room, need, .. } => {
            let Some(rooms) = world.rooms else { return };
            for record in rooms.iter() {
                if record.id() == room
                    || !record.is_working()
                    || !record.serves(need.room_need())
                    || visit::offers(world, commons, record, need, stocks).is_err()
                {
                    continue;
                }
                let other = record.entity();
                let len = commons.claims.line_len(other);
                if let Some(spot) = visit::room_line_slot(world, record, len) {
                    let wait =
                        len + usize::from(commons.life.occupied_restrooms.contains(&record.id()));
                    candidates.push((
                        other,
                        wait,
                        spot,
                        Task::Visit {
                            room: record.id(),
                            need,
                            stage: Stage::Wait {
                                line: Some(other),
                                kind: UseKind::Toilet,
                                since,
                            },
                        },
                    ));
                }
            }
        }
        _ => return,
    }
    let old_cost = ahead as f32 * tuning::LOOSE_LINE_METRES;
    let best = candidates
        .into_iter()
        .filter_map(|(other, len, spot, task)| {
            if len + 2 > ahead {
                return None;
            }
            let budget = old_cost - (len + 1) as f32 * tuning::LOOSE_LINE_METRES;
            if pos.distance(spot.pos) > budget {
                return None;
            }
            let tile = world.goal_tile(spot.pos, world.level_at(spot.pos))?;
            let route = world.route(pos, tile, spot.pos)?;
            let cost = route.path.len() as f32 + len as f32 * tuning::LOOSE_LINE_METRES;
            (cost + tuning::LOOSE_LINE_METRES <= old_cost)
                .then_some((cost, other, spot, task, tile, route))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    if let Some((_, other, spot, task, tile, route)) = best {
        commons.claims.leave(old, entity);
        commons.claims.join(other, entity);
        *walker = crate::Walker::following(
            route,
            pos,
            WalkGoal {
                tile,
                spot,
                keep_height: false,
                straight: false,
            },
            world.nav.revision(),
        );
        brain.set_task(task, now);
    }
}

pub(super) fn open_lanes(mut commands: Commands) {
    commands.spawn((QueueLanes::default(), Replicated));
}

pub(super) fn receive_paint(
    mut commands: MessageReader<FromClient<QueuePaint>>,
    mut lanes: ResMut<QueueLanes>,
    nav: Res<nav::NavGrid>,
    site: Option<Res<protocol::site::Site>>,
    mut rejected: MessageWriter<ToClients<protocol::feedback::CommandRejected>>,
) {
    for command in commands.read() {
        if let Err(reason) = edit_lane(&mut lanes, &command.message, &nav, site.as_deref()) {
            net::reject(&mut rejected, command.client_id, reason);
        }
    }
}

fn edit_lane(
    lanes: &mut QueueLanes,
    command: &QueuePaint,
    nav: &nav::NavGrid,
    site: Option<&protocol::site::Site>,
) -> Result<(), &'static str> {
    let start = match command {
        QueuePaint::Erase(tile) => *tile,
        QueuePaint::Paint(stroke) => *stroke.first().ok_or("Choose a starting tile")?,
    };
    let existing = lanes.0.iter().find_map(|(&head, line)| {
        line.iter()
            .position(|&tile| tile == start)
            .map(|index| (head, index))
    });
    let QueuePaint::Paint(stroke) = command else {
        if let Some((head, _)) = existing {
            lanes.0.remove(&head);
        }
        return Ok(());
    };
    let (head, keep) = existing.unwrap_or((start, 0));
    if stroke.len() > MAX_QUEUE_TILES.saturating_sub(keep) {
        return Err("Queue is too long");
    }
    let mut path = existing
        .map(|_| lanes.0[&head][..keep].to_vec())
        .unwrap_or_default();
    path.extend_from_slice(stroke);
    let mut seen = std::collections::HashSet::new();
    for &tile in &path {
        if !nav.is_walkable(tile) || site.is_some_and(|s| !s.contains(tile)) {
            return Err("Queues need walkable ground");
        }
        if !seen.insert(tile)
            || lanes
                .0
                .iter()
                .any(|(&other, line)| other != head && line.contains(&tile))
        {
            return Err("Queue lines cannot cross");
        }
    }
    if !path.windows(2).all(|pair| {
        let (a, b) = (pair[0], pair[1]);
        a.level == b.level && a.x.abs_diff(b.x) + a.z.abs_diff(b.z) == 1 && nav.can_step(a, b)
    }) {
        return Err("Queue marks must connect across open edges");
    }
    lanes.0.insert(head, path);
    Ok(())
}

/// A painted lane ends at its first obstructed edge, even if it was valid when drawn.
pub(super) fn painted_path<'a>(world: &'a Surroundings, head: TilePos) -> Option<&'a [TilePos]> {
    let path = world.lanes?.0.get(&head)?;
    let len = if world.nav.is_walkable(head) {
        1 + path
            .windows(2)
            .take_while(|pair| world.nav.can_step(pair[0], pair[1]))
            .count()
    } else {
        0
    };
    Some(&path[..len.min(path.len())])
}

pub(super) fn painted_slots(
    world: &Surroundings,
    head: TilePos,
    socket: Pose,
) -> Option<Vec<Pose>> {
    let path = painted_path(world, head)?;
    if path.is_empty() {
        return Some(Vec::new());
    }
    let mut slots = vec![socket];
    for edge in path.windows(2) {
        let pos = edge[1].center();
        slots.push(Pose::new(pos, yaw_towards(slots.last()?.pos - pos)));
    }
    Some(slots)
}

pub(super) fn move_to_slot(
    walker: &mut crate::Walker,
    motion: &mut protocol::peons::PeonMotion,
    spot: Pose,
    speed: f32,
    world: &Surroundings,
) {
    if world.tile_at(motion.pos) == world.tile_at(spot.pos) {
        walker.stop();
        crate::shuffle_towards(motion, spot, speed);
    } else if walker.goal.is_some_and(|goal| goal.spot == spot)
        || crate::start_walk(walker, motion.pos, spot, false, world)
    {
        crate::walk(walker, motion, speed, world);
    } else {
        walker.stop();
        motion.moving = false;
    }
}
