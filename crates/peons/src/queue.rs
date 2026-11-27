//! Lines of peons waiting for an object.
//!
//! The first place in a line is the object's `use` socket. The rest run
//! back from it, [`tuning::QUEUE_SPACING`] apart, straight away from the
//! object while the way is clear and turning left or right where it is not.
//! Each waiting peon faces the one ahead. When the front is served everyone
//! moves up one place.

use std::collections::HashMap;

use bevy::prelude::*;
use content::{Pose, yaw_towards};
use protocol::build::PlacedObject;
use protocol::coords::TilePos;

use crate::{Claims, Surroundings, tuning};

/// The places of the lines worked out this tick, by object.
#[derive(Default, Debug)]
pub struct Lines {
    slots: HashMap<Entity, Vec<Pose>>,
}

impl Lines {
    /// Where place `place` of the line for `object` is: 0 is the `use`
    /// socket. Places past the end of the line share its last place.
    pub fn slot(&mut self, world: &Surroundings, object: Entity, place: usize) -> Option<Pose> {
        let slots = self.slots.entry(object).or_insert_with(|| {
            world
                .index
                .get(object)
                .map(|placed| line_slots(world, placed))
                .unwrap_or_default()
        });
        slots.get(place.min(slots.len().checked_sub(1)?)).copied()
    }
}

/// The places of the line for `object`, front first, up to
/// [`tuning::QUEUE_SLOTS`] of them.
pub fn line_slots(world: &Surroundings, object: &PlacedObject) -> Vec<Pose> {
    let socket = world.use_spot(object);
    let level = object.origin.level;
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
/// should join it. Nobody in line: no, walk up and use it.
pub fn should_join(
    world: &Surroundings,
    lines: &mut Lines,
    claims: &Claims,
    object: Entity,
    peon: Entity,
    pos: Vec3,
) -> bool {
    let len = claims.line_len(object);
    if len == 0 {
        return false;
    }
    let place = claims.place(object, peon).unwrap_or(len);
    let near = |slot: Option<Pose>| {
        slot.is_some_and(|slot| {
            Vec2::new(slot.pos.x - pos.x, slot.pos.z - pos.z).length() <= tuning::QUEUE_DISTANCE
        })
    };
    near(lines.slot(world, object, place)) || near(lines.slot(world, object, 0))
}
