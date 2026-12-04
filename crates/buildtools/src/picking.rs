//! Pick the first piece of construction the cursor hits on the active level.

use bevy::{ecs::system::SystemParam, prelude::*};
use build::{Blueprints, ObjectIndex, Target};
use camera::CursorOnPlane;
use grid::{Grid, Layer};
use protocol::build::{Blueprint, BlueprintWork, BuildCommand, PlacedObject};
use protocol::defs::{GameData, ObjectLayer};
use protocol::coords::{
    CHUNK_SIZE, Edge, EdgeAxis, Level, TilePos, TileRect, WALL_HEIGHT, WALL_THICKNESS, WallRun,
    level_floor_y,
};
use view::{Pickable3d, WallDisplay, picking::ray_box};

use crate::Gesture;

#[derive(SystemParam)]
pub(super) struct ConstructionPicker<'w, 's> {
    objects: Query<
        'w,
        's,
        (
            Entity,
            Option<&'static PlacedObject>,
            Option<&'static Blueprint>,
            &'static Transform,
            &'static Pickable3d,
            &'static Visibility,
        ),
    >,
    pub(super) index: Res<'w, ObjectIndex>,
    plans: Res<'w, Blueprints>,
    grid: Res<'w, Grid>,
    walls: Res<'w, WallDisplay>,
}

impl ConstructionPicker<'_, '_> {
    pub(super) fn movable_door(&self, edge: Edge, data: &GameData) -> bool {
        self.plans.wall(edge).is_none() && data.wall_passable(self.grid.wall(edge))
    }

    /// An existing wall face takes precedence over the grid edge beneath the cursor.
    pub(super) fn door_edge(&self, cursor: &CursorOnPlane) -> Option<Edge> {
        if let Some(ray) = cursor.ray {
            let planned = self.plans.iter().filter_map(|(_, work)| match *work {
                BlueprintWork::Wall { edge, wall } if edge.level == cursor.level && !wall.is_none() => {
                    edge_hit(edge, WALL_HEIGHT, ray)
                }
                _ => None,
            });
            if let Some((_, edge)) = self.wall_at_cursor(cursor)
                .into_iter()
                .chain(planned)
                .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
            {
                return Some(edge);
            }
        }
        let point = cursor.point?;
        TilePos::from_world(point, cursor.level)
            .edges()
            .into_iter()
            .min_by(|a, b| {
                a.center()
                    .distance_squared(point)
                    .total_cmp(&b.center().distance_squared(point))
            })
    }

    fn wall_at_cursor(&self, cursor: &CursorOnPlane) -> Option<(f32, Edge)> {
        wall_hit(&self.grid, cursor.level, self.walls.height(), cursor.ray?)
    }

    pub(super) fn bulldoze_command(
        &self,
        cursor: &CursorOnPlane,
        pressed: bool,
        gesture: &mut Gesture,
    ) -> Option<BuildCommand> {
        let tile = cursor.point.map(|p| TilePos::from_world(p, cursor.level));
        if !pressed
            && let (Gesture::Bulldoze(Target::Tile(start)), Some(end)) = (*gesture, tile)
            && start != end
        {
            return (start.level == end.level).then(|| BuildCommand::RemoveFloor {
                rect: TileRect::from_corners(start, end),
            });
        }
        let target = self.at_cursor(cursor, tile)?;
        if pressed {
            // Rectangular drags start on the floor plane, even when the click
            // hit the top of an object in front of that tile.
            let start = match (target, tile) {
                (Target::Tile(_), Some(floor)) => Target::Tile(floor),
                _ => target,
            };
            *gesture = Gesture::Bulldoze(start);
        }
        let start = match *gesture {
            Gesture::Bulldoze(start) => start,
            _ => target,
        };
        if let Target::Edge(start) = start {
            let Target::Edge(end) = target else {
                return None;
            };
            return aligned_run(start, end).map(|run| BuildCommand::RemoveWalls { run });
        }
        let Target::Tile(tile) = target else {
            return None;
        };
        Some(if top_object(&self.index, &self.plans, tile).is_some() {
            BuildCommand::RemoveObject { tile }
        } else {
            BuildCommand::RemoveFloor {
                rect: TileRect::single(tile),
            }
        })
    }

    fn at_cursor(&self, cursor: &CursorOnPlane, tile: Option<TilePos>) -> Option<Target> {
        if let Some(ray) = cursor.ray {
            let object = self
                .objects
                .iter()
                .filter_map(|(entity, object, blueprint, transform, bounds, visibility)| {
                    let object = object.or_else(|| blueprint?.work.planned_object())?;
                    Some((entity, object, transform, bounds, visibility))
                })
                .filter(|(_, object, _, _, visibility)| {
                    object.origin.level == cursor.level && **visibility != Visibility::Hidden
                })
                .filter_map(|(entity, object, transform, bounds, _)| {
                    Some((bounds.hit(transform, ray)?, entity, object))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((distance, edge)) = self.wall_at_cursor(cursor)
                && object.is_none_or(|(object_distance, ..)| distance < object_distance)
            {
                return Some(Target::Edge(edge));
            }
            if let Some((distance, entity, object)) = object {
                // The server addresses an object by tile, standing objects first.
                // A pad can have furniture on some of its tiles.
                let hit = TilePos::from_world(ray.get_point(distance), cursor.level);
                return std::iter::once(hit)
                    .chain(object.tiles())
                    .find(|&tile| top_object(&self.index, &self.plans, tile) == Some(entity))
                    .map(Target::Tile);
            }
        }
        tile.map(Target::Tile)
    }
}

/// A straight run including both pointed-at edges.
pub(super) fn aligned_run(start: Edge, end: Edge) -> Option<WallRun> {
    let aligned = start.level == end.level
        && start.axis == end.axis
        && match start.axis {
            EdgeAxis::X => start.z == end.z,
            EdgeAxis::Z => start.x == end.x,
        };
    aligned.then(|| WallRun::between(start.min(end).start(), start.max(end).end()))
}

/// Wall meshes are batched per chunk. Test only chunks intersected by the ray,
/// then their occupied edges at the height currently drawn.
fn wall_hit(grid: &Grid, level: Level, height: f32, ray: Ray3d) -> Option<(f32, Edge)> {
    let half = WALL_THICKNESS * 0.5;
    let margin = Vec3::new(half, 0.0, half);
    let mut nearest: Option<(f32, Edge)> = None;
    for (key, chunk) in grid.chunks().filter(|(key, _)| key.level == level) {
        let tile = key.origin();
        let origin = Vec3::new(tile.x as f32, level_floor_y(level), tile.z as f32);
        let far = origin + Vec3::new(CHUNK_SIZE as f32, height, CHUNK_SIZE as f32);
        if ray_box(ray.origin, *ray.direction, origin - margin, far + margin).is_none() {
            continue;
        }
        for layer in [Layer::WallNorth, Layer::WallWest] {
            for (index, &wall) in chunk.layer(layer).iter().enumerate() {
                if wall == 0 {
                    continue;
                }
                let tile = key.tile(index);
                let edge = if layer == Layer::WallNorth {
                    tile.north_edge()
                } else {
                    tile.west_edge()
                };
                if let Some(hit) = edge_hit(edge, height, ray)
                    && nearest.is_none_or(|best| hit < best)
                {
                    nearest = Some(hit);
                }
            }
        }
    }
    nearest
}

fn edge_hit(edge: Edge, height: f32, ray: Ray3d) -> Option<(f32, Edge)> {
    let thickness = match edge.axis {
        EdgeAxis::X => Vec3::Z,
        EdgeAxis::Z => Vec3::X,
    } * (WALL_THICKNESS * 0.5);
    let min = edge.start().world() - thickness;
    let max = edge.end().world() + thickness + Vec3::Y * height;
    ray_box(ray.origin, *ray.direction, min, max).map(|distance| (distance, edge))
}

/// Match the server's planned/standing and equipment/ground-layer precedence.
pub(super) fn top_object(index: &ObjectIndex, plans: &Blueprints, tile: TilePos) -> Option<Entity> {
    [ObjectLayer::Standard, ObjectLayer::Ground].into_iter().find_map(|layer| {
        plans.objects().at(tile, layer).or_else(|| index.at(tile, layer).filter(|&entity| {
            index.get(entity).is_none_or(|object| plans.demolition_of(object).is_none())
        }))
    })
}
