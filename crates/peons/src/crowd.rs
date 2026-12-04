//! Personal space on ordinary walking routes. A snapshot keeps passing decisions
//! independent of the order in which the walkers take their steps.
use std::{cell::Cell, collections::HashMap};

use bevy::prelude::*;
use nav::NavGrid;
use protocol::coords::TilePos;

#[derive(Default)]
pub(super) struct Crowd {
    tiles: HashMap<TilePos, Vec<(u64, Vec3)>>,
    pub current: Cell<u64>,
}

impl Crowd {
    pub fn from_walkers(walkers: impl Iterator<Item = (u64, Vec3)>) -> Self {
        let mut crowd = Self::default();
        for (serial, pos) in walkers {
            let tile = TilePos::from_world(pos, super::level_of_y(pos.y));
            crowd.tiles.entry(tile).or_default().push((serial, pos));
        }
        crowd
    }

    pub fn advance(
        &self,
        pos: Vec3,
        forward: Vec3,
        budget: f32,
        target: Vec3,
        nav: &NavGrid,
    ) -> Vec3 {
        let step = forward * budget;
        let tile = TilePos::from_world(pos, super::level_of_y(pos.y));
        let right = Vec3::new(-forward.z, 0.0, forward.x);
        let mut nearest = None;
        for dz in -1..=1 {
            for dx in -1..=1 {
                let neighbor = tile.offset(dx, dz);
                let Some(people) = self.tiles.get(&neighbor) else {
                    continue;
                };
                if neighbor != tile && !nav.can_step(tile, neighbor) {
                    continue;
                }
                for &(serial, other) in people {
                    if serial == self.current.get() {
                        continue;
                    }
                    let delta = other - pos;
                    // Let the older walker lead away from a shared spawn point.
                    if delta.length_squared() < 0.01 && self.current.get() < serial {
                        continue;
                    }
                    let ahead = delta.dot(forward);
                    let side = delta.dot(right);
                    if delta.y.abs() > 0.45 || !(0.0..0.9).contains(&ahead) || side.abs() >= 0.5 {
                        continue;
                    }
                    let key = (delta.length_squared(), serial);
                    if nearest.is_none_or(|(old, _)| key < old) {
                        nearest = Some((key, side));
                    }
                }
            }
        }
        let Some((_, side)) = nearest else {
            return pos + step;
        };
        let pass = if side > 0.08 { -right } else { right };
        for sideways in [pass, -pass] {
            // Taper the sidestep at a waypoint so even a crowded destination
            // can be reached. Service and boarding positions must stay exact.
            let lateral = (target.distance(pos) / 0.6).min(1.0);
            let next = pos + (forward * 0.45 + sideways * 0.8 * lateral) * budget;
            // Allow room for the body beside the centre and for the return
            // to the current route. Slow down in a narrow passage.
            if nav.clear_floor_segment(pos, next, tile.level)
                && nav.clear_floor_segment(next, target, tile.level)
            {
                return next;
            }
        }
        pos + step * 0.35
    }
}
