//! Planned work: blueprints laid out and paid for but not yet built.
//!
//! The [`Blueprints`] index is kept on server and client from replicated
//! [`Blueprint`] components, the same way [`ObjectIndex`] follows
//! [`PlacedObject`]. A [`BuildContext`] that carries it validates against
//! the world as it will be once every blueprint is done: a planned floor
//! counts as floor, a planned wall as a wall, a planned object takes up its
//! footprint, and an object marked for demolition is already gone. So new
//! work fits around planned work, on every client's ghost as on the server.
//!
//! What planning cannot change is refused or turned around:
//!
//! - A doorway can replace a planned solid wall, refunding the wall. Other
//!   floor or wall placements on reserved tiles or edges are skipped.
//! - Removing a planned floor, wall or object calls its blueprint off with
//!   [`BuildChange::CancelBlueprint`], which refunds all it cost.
//!
//! With [`Construction::Staffed`] the server turns an accepted plan into
//! blueprints ([`queue_plan`]) instead of applying it. The `construction`
//! crate then has technicians build them.

use std::collections::HashMap;

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use protocol::build::{Blueprint, BlueprintWork, BuildCommand, FloorId, PlacedObject, WallId};
use protocol::coords::{Edge, TilePos};
use protocol::defs::{GameData, ObjectLayer};
use protocol::players::PlayerId;

use crate::{BuildChange, BuildContext, BuildPlan, ObjectIndex, ObjectKey};

/// Whether accepted build commands take effect at once or are laid out as
/// blueprints for technicians to build. A server setting, not replicated:
/// clients validate against blueprints either way.
///
/// Instant is the default, for tests, scripted ports and the demo. The game
/// and the dedicated server choose staffed for a game a person plays.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Construction {
    #[default]
    Instant,
    Staffed,
}

/// Every blueprint, by what it covers. Server and client.
#[derive(Resource, Default, Debug)]
pub struct Blueprints {
    /// Each blueprint's work and what it cost.
    work: HashMap<Entity, (BlueprintWork, i64)>,
    /// Planned floor per tile: a floor to lay, or none for floor to take up
    /// or a stairwell to cut. The blueprint that plans it.
    floors: HashMap<TilePos, (FloorId, Entity)>,
    /// Planned wall per edge, or none for a wall to take down.
    walls: HashMap<Edge, (WallId, Entity)>,
    /// Objects to put together, keyed by their blueprint.
    objects: ObjectIndex,
    /// Objects to take apart, by [`ObjectKey`], and the blueprint doing it.
    demolished: HashMap<ObjectKey, Entity>,
    moving: HashMap<ObjectKey, Entity>,
}

impl Blueprints {
    pub fn is_empty(&self) -> bool {
        self.work.is_empty()
    }

    pub fn len(&self) -> usize {
        self.work.len()
    }

    /// The work a blueprint does.
    pub fn work(&self, entity: Entity) -> Option<&BlueprintWork> {
        self.work.get(&entity).map(|(work, _)| work)
    }

    /// What a blueprint cost, and so what calling it off refunds.
    pub fn cost(&self, entity: Entity) -> Option<i64> {
        self.work.get(&entity).map(|(_, cost)| *cost)
    }

    pub fn iter(&self) -> impl Iterator<Item = (Entity, &BlueprintWork)> {
        self.work.iter().map(|(entity, (work, _))| (*entity, work))
    }

    /// Planned floor on `tile`, and the blueprint planning it.
    pub fn floor(&self, tile: TilePos) -> Option<(FloorId, Entity)> {
        self.floors.get(&tile).copied()
    }

    /// Planned wall on `edge`, and the blueprint planning it.
    pub fn wall(&self, edge: Edge) -> Option<(WallId, Entity)> {
        self.walls.get(&edge).copied()
    }

    pub(crate) fn wall_work(&self, edge: Edge) -> Option<(Entity, &BlueprintWork)> {
        let (_, entity) = self.wall(edge)?;
        Some((entity, self.work(entity)?))
    }

    /// Planned objects, keyed by their blueprint entity.
    pub fn objects(&self) -> &ObjectIndex {
        &self.objects
    }

    /// The blueprint taking apart the object standing as `object` does.
    pub fn demolition_of(&self, object: &PlacedObject) -> Option<Entity> {
        self.demolished.get(&ObjectKey::of(object)).copied()
    }

    pub fn move_of(&self, source: &PlacedObject) -> Option<Entity> {
        self.moving.get(&ObjectKey::of(source)).copied()
    }

    pub fn insert(&mut self, entity: Entity, work: BlueprintWork, cost: i64) {
        self.remove(entity);
        match &work {
            BlueprintWork::Floor { tile, floor } => {
                self.floors.insert(*tile, (*floor, entity));
            }
            BlueprintWork::MoveDoor { from, to, door, replacement } => {
                self.walls.insert(*from, (*replacement, entity));
                self.walls.insert(*to, (*door, entity));
            }
            BlueprintWork::Wall { edge, wall } => {
                self.walls.insert(*edge, (*wall, entity));
            }
            BlueprintWork::MoveObject { source, object } => {
                self.moving.insert(ObjectKey::of(source), entity);
                self.objects.insert(entity, object.clone());
            }
            BlueprintWork::Object { object, cut } => {
                self.objects.insert(entity, object.clone());
                for tile in cut {
                    self.floors.insert(*tile, (FloorId::NONE, entity));
                }
            }
            BlueprintWork::Demolish { object } => {
                self.demolished.insert(ObjectKey::of(object), entity);
            }
        }
        self.work.insert(entity, (work, cost));
    }

    pub fn remove(&mut self, entity: Entity) {
        let Some((work, _)) = self.work.remove(&entity) else {
            return;
        };
        let drop_floor = |tile: TilePos, floors: &mut HashMap<TilePos, (FloorId, Entity)>| {
            if floors.get(&tile).is_some_and(|(_, e)| *e == entity) {
                floors.remove(&tile);
            }
        };
        match work {
            BlueprintWork::Floor { tile, .. } => drop_floor(tile, &mut self.floors),
            BlueprintWork::MoveDoor { from, to, .. } => {
                for edge in [from, to] {
                    if self.walls.get(&edge).is_some_and(|(_, e)| *e == entity) {
                        self.walls.remove(&edge);
                    }
                }
            }
            BlueprintWork::Wall { edge, .. } => {
                if self.walls.get(&edge).is_some_and(|(_, e)| *e == entity) {
                    self.walls.remove(&edge);
                }
            }
            BlueprintWork::MoveObject { source, .. } => {
                self.moving.remove(&ObjectKey::of(&source));
                self.objects.remove(entity);
            }
            BlueprintWork::Object { cut, .. } => {
                self.objects.remove(entity);
                for tile in cut {
                    drop_floor(tile, &mut self.floors);
                }
            }
            BlueprintWork::Demolish { object } => {
                let key = ObjectKey::of(&object);
                if self.demolished.get(&key) == Some(&entity) {
                    self.demolished.remove(&key);
                }
            }
        }
    }
}

pub(crate) fn index_inserted_blueprint(
    insert: On<Insert<Blueprint>>,
    blueprints: Query<&Blueprint>,
    mut index: ResMut<Blueprints>,
) {
    if let Ok(blueprint) = blueprints.get(insert.entity) {
        index.insert(insert.entity, blueprint.work.clone(), blueprint.cost);
    }
}

pub(crate) fn unindex_removed_blueprint(
    remove: On<Remove<Blueprint>>,
    mut index: ResMut<Blueprints>,
) {
    index.remove(remove.entity);
}

/// Reads of the world through a [`BuildContext`]: real, with the
/// blueprints laid over it when the context carries them.
impl BuildContext<'_> {
    /// The context without blueprints: the world as it stands now.
    pub fn as_built(&self) -> Self {
        Self {
            plans: None,
            ..*self
        }
    }

    pub fn floor(&self, tile: TilePos) -> FloorId {
        self.plans
            .and_then(|plans| plans.floor(tile))
            .map_or_else(|| self.grid.floor(tile), |(floor, _)| floor)
    }

    pub fn has_floor(&self, tile: TilePos) -> bool {
        !self.floor(tile).is_none()
    }

    pub fn wall(&self, edge: Edge) -> WallId {
        self.plans
            .and_then(|plans| plans.wall(edge))
            .map_or_else(|| self.grid.wall(edge), |(wall, _)| wall)
    }

    pub fn has_wall(&self, edge: Edge) -> bool {
        !self.wall(edge).is_none()
    }

    /// The object on `layer` covering `tile`: a planned one first, then a
    /// standing one that is not marked for demolition. A planned object's
    /// entity is its blueprint.
    pub fn object_at(&self, tile: TilePos, layer: ObjectLayer) -> Option<Entity> {
        let standing = self.objects.at(tile, layer).filter(|e| Some(*e) != self.moving);
        let Some(plans) = self.plans else {
            return standing;
        };
        plans.objects.at(tile, layer).or_else(|| {
            standing.filter(|&entity| {
                self.objects
                    .get(entity)
                    .is_none_or(|object| plans.demolition_of(object).is_none())
            })
        })
    }

    /// A standing or planned object by entity.
    pub fn object(&self, entity: Entity) -> Option<&PlacedObject> {
        self.objects
            .get(entity)
            .or_else(|| self.plans.and_then(|plans| plans.objects.get(entity)))
    }

    /// The object covering `tile`, standing objects first.
    pub fn top_object_at(&self, tile: TilePos) -> Option<Entity> {
        self.object_at(tile, ObjectLayer::Standard)
            .or_else(|| self.object_at(tile, ObjectLayer::Ground))
    }

    pub fn object_key(&self, entity: Entity) -> Option<ObjectKey> {
        self.object(entity).map(ObjectKey::of)
    }

    /// Whether `edge` runs through the middle of an object.
    pub fn splits_object(&self, edge: Edge) -> bool {
        let [a, b] = edge.tiles();
        [ObjectLayer::Standard, ObjectLayer::Ground]
            .into_iter()
            .any(|layer| {
                let here = self.object_at(a, layer);
                here.is_some() && here == self.object_at(b, layer)
            })
    }

    /// Whether `entity` is a blueprint rather than a standing object.
    pub fn is_blueprint(&self, entity: Entity) -> bool {
        self.plans.is_some_and(|plans| plans.work(entity).is_some())
    }

    /// The blueprint laying floor (not taking it up) on `tile`.
    pub(crate) fn planned_floor(&self, tile: TilePos) -> Option<Entity> {
        let (floor, entity) = self.plans?.floor(tile)?;
        let laying = matches!(
            self.plans?.work(entity),
            Some(BlueprintWork::Floor { .. })
        );
        (laying && !floor.is_none()).then_some(entity)
    }

    /// The blueprint raising a wall (not taking one down) on `edge`.
    pub(crate) fn planned_wall(&self, edge: Edge) -> Option<Entity> {
        let (wall, entity) = self.plans?.wall(edge)?;
        (!wall.is_none()).then_some(entity)
    }

    /// Whether any blueprint plans work on `tile`'s floor, or `edge`.
    pub(crate) fn floor_is_planned(&self, tile: TilePos) -> bool {
        self.plans.is_some_and(|plans| plans.floor(tile).is_some())
    }

    pub(crate) fn wall_is_planned(&self, edge: Edge) -> bool {
        self.plans.is_some_and(|plans| plans.wall(edge).is_some())
    }

    /// Calling off blueprint `entity`, refunding all it cost.
    pub(crate) fn cancel(&self, entity: Entity) -> BuildChange {
        let refund = self
            .plans
            .and_then(|plans| plans.cost(entity))
            .unwrap_or(0);
        BuildChange::CancelBlueprint { entity, refund }
    }
}

/// Turns an accepted plan into blueprints instead of applying it, for
/// [`Construction::Staffed`]. Calls off cancelled blueprints at once.
/// Returns the blueprints spawned.
pub fn queue_plan(
    world: &mut World,
    command: &BuildCommand,
    plan: &BuildPlan,
    owner: Option<PlayerId>,
) -> Vec<Entity> {
    if let BuildCommand::MoveDoor { from, to } = *command {
        let grid = world.resource::<grid::Grid>();
        let work = BlueprintWork::MoveDoor {
            from, to, door: grid.wall(from), replacement: grid.wall(to),
        };
        return vec![world.spawn((Blueprint { work, cost: 0, owner }, Replicated)).id()];
    }
    let mut works: Vec<(BlueprintWork, i64)> = Vec::new();
    {
        let data = world.resource::<GameData>();
        let placing_object = matches!(command, BuildCommand::PlaceObject { .. });
        let mut cut = Vec::new();
        for change in &plan.changes {
            match change {
                BuildChange::Floor { tile, floor } if placing_object => {
                    debug_assert!(floor.is_none(), "an object only cuts floor");
                    cut.push(*tile);
                }
                BuildChange::Floor { tile, floor } => {
                    let cost = data.floor(*floor).map_or(0, |def| def.cost);
                    works.push((
                        BlueprintWork::Floor {
                            tile: *tile,
                            floor: *floor,
                        },
                        if floor.is_none() { 0 } else { cost },
                    ));
                }
                BuildChange::Wall { edge, wall } => {
                    let cost = data.wall(*wall).map_or(0, |def| def.cost);
                    works.push((
                        BlueprintWork::Wall {
                            edge: *edge,
                            wall: *wall,
                        },
                        if wall.is_none() { 0 } else { cost },
                    ));
                }
                BuildChange::SpawnObject(object) => {
                    let cost = data.object(&object.def).map_or(0, |def| def.cost);
                    works.push((
                        BlueprintWork::Object {
                            object: object.clone(),
                            cut: std::mem::take(&mut cut),
                        },
                        cost,
                    ));
                }
                BuildChange::DespawnObject { object, .. } => {
                    works.push((
                        BlueprintWork::Demolish {
                            object: object.clone(),
                        },
                        0,
                    ));
                }
                BuildChange::MoveObject { source, object, .. } => {
                    works.push((BlueprintWork::MoveObject { source: source.clone(), object: object.clone() }, 0));
                }
                BuildChange::CancelBlueprint { .. } => {}
            }
        }
    }
    for change in &plan.changes {
        if let BuildChange::CancelBlueprint { entity, .. } = change
            && world.get::<Blueprint>(*entity).is_some()
        {
            world.despawn(*entity);
        }
    }
    let mut spawned = Vec::with_capacity(works.len());
    for (work, cost) in works {
        spawned.push(
            world
                .spawn((Blueprint { work, cost, owner }, Replicated))
                .id(),
        );
    }
    spawned
}
