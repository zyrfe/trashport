//! Whether a point in the world can be seen from the camera, for labels
//! drawn as UI (thought bubbles, markers, badges), which would otherwise
//! show through walls and buildings.
//!
//! Walls are found by walking the tile grid from the point towards the eye,
//! only as far as the ray is low enough to hit a wall; floors of the levels
//! shown by checking where the ray crosses each level's floor height; and
//! objects and ships by their pick boxes.

use bevy::prelude::*;
use grid::Grid;
use protocol::coords::{Edge, EdgeAxis, Level, TilePos, level_floor_y};

use crate::picking::Pickable3d;

/// Whether a wall stands across the ray from `point` to `eye`, below
/// `wall_height` above the floor of a level up to `top_level`.
pub fn wall_between(grid: &Grid, eye: Vec3, point: Vec3, wall_height: f32, top_level: Level) -> bool {
    let delta = eye - point;
    let highest = level_floor_y(top_level) + wall_height;
    // How far along the ray it stays low enough to meet a wall.
    let t_end = if delta.y > 1e-4 {
        ((highest - point.y) / delta.y).clamp(0.0, 1.0)
    } else if point.y <= highest {
        1.0
    } else {
        0.0
    };
    if t_end <= 0.0 {
        return false;
    }
    let level_at = |y: f32| -> Option<Level> {
        if y < 0.0 {
            return None;
        }
        let level = (y / protocol::coords::LEVEL_HEIGHT).floor() as i32;
        if level < 0 || level > top_level as i32 {
            return None;
        }
        let level = level as Level;
        (y - level_floor_y(level) <= wall_height).then_some(level)
    };
    // Grid lines crossed in x, then in z, each tested where crossed.
    let check_axis = |along_x: bool| -> bool {
        let (p0, d) = if along_x {
            (point.x, delta.x)
        } else {
            (point.z, delta.z)
        };
        if d.abs() < 1e-6 {
            return false;
        }
        let end = p0 + d * t_end;
        let (lo, hi) = if d > 0.0 { (p0, end) } else { (end, p0) };
        let mut line = lo.ceil() as i32;
        // Guard against very long walks.
        let mut steps = 0;
        while (line as f32) <= hi && steps < 400 {
            steps += 1;
            let t = (line as f32 - p0) / d;
            if !(0.0..=t_end).contains(&t) {
                line += 1;
                continue;
            }
            let at = point + delta * t;
            if let Some(level) = level_at(at.y) {
                let edge = if along_x {
                    Edge::new(line, at.z.floor() as i32, level, EdgeAxis::Z)
                } else {
                    Edge::new(at.x.floor() as i32, line, level, EdgeAxis::X)
                };
                if grid.has_wall(edge) {
                    return true;
                }
            }
            line += 1;
        }
        false
    };
    check_axis(true) || check_axis(false)
}

/// Whether the floor of a shown level above `point` covers it from `eye`.
pub fn floor_between(grid: &Grid, eye: Vec3, point: Vec3, top_level: Level) -> bool {
    for level in 1..=top_level {
        let y = level_floor_y(level);
        if !(point.y < y - 0.05 && eye.y > y) {
            continue;
        }
        let t = (y - point.y) / (eye.y - point.y);
        let at = point + (eye - point) * t;
        if grid.has_floor(TilePos::from_world(at, level)) {
            return true;
        }
    }
    false
}

/// Whether one of `blockers` stands between `eye` and `point`.
pub fn box_between<'a>(
    eye: Vec3,
    point: Vec3,
    blockers: impl IntoIterator<Item = (&'a Transform, &'a Pickable3d)>,
) -> bool {
    let Ok(direction) = Dir3::new(point - eye) else {
        return false;
    };
    let distance = eye.distance(point);
    let ray = Ray3d::new(eye, direction);
    blockers.into_iter().any(|(transform, pickable)| {
        pickable
            .hit(transform, ray)
            .is_some_and(|hit| hit < distance - 0.3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::build::{FloorId, WallId};

    #[test]
    fn walls_hide_what_is_behind_them() {
        let mut grid = Grid::default();
        // A wall along x = 10, from z = 0 to 5.
        for z in 0..5 {
            grid.set_wall(TilePos::new(10, z, 0).west_edge(), WallId(1));
        }
        // A low camera: from high up, a wall this close to a point does
        // not reach the line of sight to its head.
        let eye = Vec3::new(40.0, 10.0, 2.5);
        let behind = Vec3::new(8.5, 2.0, 2.5);
        assert!(!wall_between(&grid, Vec3::new(40.0, 25.0, 2.5), behind, 3.0, 0));
        let in_front = Vec3::new(11.5, 2.0, 2.5);
        assert!(wall_between(&grid, eye, behind, 3.0, 0));
        assert!(!wall_between(&grid, eye, in_front, 3.0, 0));
        // Low walls hide nothing at head height.
        assert!(!wall_between(&grid, eye, behind, 0.5, 0));
        // Past the end of the wall.
        assert!(!wall_between(&grid, eye, Vec3::new(8.5, 2.0, 7.5), 3.0, 0));
        // A wall on a hidden level does not count.
        let mut upper = Grid::default();
        upper.set_wall(TilePos::new(10, 2, 1).west_edge(), WallId(1));
        let high = Vec3::new(8.5, 5.0, 2.5);
        assert!(wall_between(&upper, eye, high, 3.0, 1));
        assert!(!wall_between(&upper, eye, high, 3.0, 0));
    }

    #[test]
    fn upper_floors_cover_the_level_below() {
        let mut grid = Grid::default();
        for x in 0..6 {
            for z in 0..6 {
                grid.set_floor(TilePos::new(x, z, 1), FloorId(1));
            }
        }
        let eye = Vec3::new(30.0, 30.0, 30.0);
        let under = Vec3::new(3.0, 2.0, 3.0);
        assert!(floor_between(&grid, eye, under, 1));
        assert!(!floor_between(&grid, eye, under, 0));
        assert!(!floor_between(&grid, eye, Vec3::new(20.0, 2.0, 20.0), 1));
    }

    #[test]
    fn boxes_in_the_way_hide() {
        let cabinet = Pickable3d::new(
            Vec3::new(-0.5, 0.0, -0.5),
            Vec3::new(0.5, 2.0, 0.5),
            crate::picking::PickKind::Object,
        );
        let at = Transform::from_xyz(5.0, 0.0, 0.0);
        let eye = Vec3::new(20.0, 3.0, 0.0);
        assert!(box_between(eye, Vec3::new(2.0, 1.5, 0.0), [(&at, &cabinet)]));
        assert!(!box_between(eye, Vec3::new(8.0, 1.5, 0.0), [(&at, &cabinet)]));
    }
}
