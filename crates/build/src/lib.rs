//! Construction: floor, wall and object commands, their validation, and how
//! the server applies them.
//!
//! Validation is a pure function, [`plan`], over a [`BuildContext`]. The
//! server runs it for every [`BuildCommand`] it receives; clients run the
//! same function to colour the ghost preview.
//!
//! The server processes commands one at a time, in order:
//!
//! 1. [`plan`] validates the command against the grid and objects and lists
//!    the changes and their cost. Rectangle and run commands skip the tiles
//!    and edges that cannot change and fail only if none can.
//! 2. [`BuildRequest`] is triggered. Observers can refuse it. This is the
//!    hook for the economy: check the player's wallet here.
//! 3. The changes are applied to the [`Grid`] and placed-object entities.
//! 4. [`BuildApplied`] is triggered. This is the hook for charging money and
//!    recording ownership.
//!
//! With [`Construction::Staffed`], step 3 lays the changes out as
//! [`Blueprint`]s instead (see [`plans`]); money still moves at step 4, when
//! the work is ordered. Validation always counts blueprints as built.

use std::collections::HashMap;
use std::fmt;

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use grid::Grid;
use net::is_server;
use protocol::build::{Blueprint, BlueprintWork, BuildCommand, FloorId, PlacedObject, WallId, footprint_rect};
use protocol::coords::{Edge, Level, TilePos};
use protocol::defs::{GameData, ObjectKind, ObjectLayer};
use protocol::feedback::CommandRejected;
use protocol::players::{Player, PlayerId};
use protocol::site::Site;

pub mod plans;
mod save;
mod stairs;
mod staff_space;

pub use plans::{Blueprints, Construction, queue_plan};
pub use stairs::{StairsRef, StairsRejection, check_stairs_placement, check_stairs_removal};

/// Largest floor rectangle one command may cover.
pub const MAX_RECT_AREA: usize = 64 * 64;
/// Longest wall run one command may cover.
pub const MAX_RUN_LEN: u16 = 256;

pub struct BuildPlugin;

impl Plugin for BuildPlugin {
    fn build(&self, app: &mut App) {
        ::save::SaveAppExt::add_save_section::<save::BuildSection>(app);
        app.init_resource::<content::ModelMetas>()
            .init_resource::<ObjectIndex>()
            .init_resource::<Blueprints>()
            .init_resource::<Construction>()
            .replicate::<PlacedObject>()
            .replicate::<Blueprint>()
            .add_client_message::<BuildCommand>(Channel::Ordered)
            .add_observer(index_inserted_object)
            .add_observer(unindex_removed_object)
            .add_observer(plans::index_inserted_blueprint)
            .add_observer(plans::unindex_removed_blueprint)
            .add_systems(
                Update,
                process_build_commands
                    .in_set(clock::CommandStep::Build)
                    .run_if(is_server),
            );
    }
}

/// Which object covers each tile, per layer. Kept up to date from
/// [`PlacedObject`] on both server and client.
#[derive(Resource, Default, Debug)]
pub struct ObjectIndex {
    tiles: HashMap<(TilePos, ObjectLayer), Entity>,
    objects: HashMap<Entity, PlacedObject>,
}

impl ObjectIndex {
    /// The object on `layer` covering `tile`.
    pub fn at(&self, tile: TilePos, layer: ObjectLayer) -> Option<Entity> {
        self.tiles.get(&(tile, layer)).copied()
    }

    /// The object covering `tile`, standing objects first.
    pub fn top_at(&self, tile: TilePos) -> Option<Entity> {
        self.at(tile, ObjectLayer::Standard)
            .or_else(|| self.at(tile, ObjectLayer::Ground))
    }

    pub fn get(&self, entity: Entity) -> Option<&PlacedObject> {
        self.objects.get(&entity)
    }

    pub fn iter(&self) -> impl Iterator<Item = (Entity, &PlacedObject)> {
        self.objects
            .iter()
            .map(|(entity, object)| (*entity, object))
    }

    pub fn len(&self) -> usize {
        self.objects.len()
    }

    pub fn is_empty(&self) -> bool {
        self.objects.is_empty()
    }

    pub fn insert(&mut self, entity: Entity, object: PlacedObject) {
        self.remove(entity);
        for tile in object.tiles() {
            self.tiles.insert((tile, object.layer), entity);
        }
        self.objects.insert(entity, object);
    }

    pub fn remove(&mut self, entity: Entity) {
        if let Some(object) = self.objects.remove(&entity) {
            for tile in object.tiles() {
                if self.tiles.get(&(tile, object.layer)) == Some(&entity) {
                    self.tiles.remove(&(tile, object.layer));
                }
            }
        }
    }

    /// Where an object stands, as a key that sorts the same way every run:
    /// see [`ObjectKey`]. `None` for an entity that is not a placed object.
    pub fn key(&self, entity: Entity) -> Option<ObjectKey> {
        self.get(entity).map(ObjectKey::of)
    }

    /// Every object, in [`ObjectKey`] order: by level, then row, then
    /// column, standing objects before ground ones. Use this, not
    /// [`ObjectIndex::iter`], wherever the order changes what happens.
    pub fn iter_sorted(&self) -> Vec<(Entity, &PlacedObject)> {
        let mut objects: Vec<(Entity, &PlacedObject)> = self.iter().collect();
        objects.sort_by_key(|(_, object)| ObjectKey::of(object));
        objects
    }

    /// Whether `edge` runs through the middle of an object, so no wall can stand there.
    pub fn splits_object(&self, edge: Edge) -> bool {
        let [a, b] = edge.tiles();
        [ObjectLayer::Standard, ObjectLayer::Ground]
            .into_iter()
            .any(|layer| self.at(a, layer).is_some() && self.at(a, layer) == self.at(b, layer))
    }
}

/// A placed object's place, as a key that sorts the same way on every run
/// and after a load: its level, the row and column of its minimum corner,
/// and its layer (standing first). No two objects share one, since objects
/// on one layer never overlap. Use it to break ties between objects instead
/// of their entities, whose ids depend on everything else spawned before.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ObjectKey {
    pub level: Level,
    pub z: i32,
    pub x: i32,
    /// 0 for standing objects, 1 for ground ones.
    pub layer: u8,
}

impl ObjectKey {
    pub fn of(object: &PlacedObject) -> Self {
        Self {
            level: object.origin.level,
            z: object.origin.z,
            x: object.origin.x,
            layer: match object.layer {
                ObjectLayer::Standard => 0,
                ObjectLayer::Ground => 1,
            },
        }
    }
}

fn index_inserted_object(
    insert: On<Insert<PlacedObject>>,
    objects: Query<&PlacedObject>,
    mut index: ResMut<ObjectIndex>,
) {
    if let Ok(object) = objects.get(insert.entity) {
        index.insert(insert.entity, object.clone());
    }
}

fn unindex_removed_object(remove: On<Remove<PlacedObject>>, mut index: ResMut<ObjectIndex>) {
    index.remove(remove.entity);
}

/// Why a command, or part of one, cannot be built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BuildRejection {
    OutOfBounds,
    NoSuchLevel(Level),
    UnknownDefinition(String),
    TooLarge,
    /// Upper floors need floor on the level below.
    NeedsSupport,
    /// The floor holds up the floor above.
    SupportsFloorAbove,
    /// Objects stand on this floor.
    SupportsObject,
    /// Walls on an upper level stand on this floor.
    SupportsWall,
    /// Upper-level walls and objects need floor beneath them.
    NeedsFloor,
    /// Another object is in the way.
    Overlaps(String),
    /// A wall runs through the footprint.
    WallInTheWay,
    /// A worker needs clear standing room at this station.
    StaffSpaceBlocked,
    WallBlocksStaffPosition,
    StaffPositionNeedsFloor,
    /// The wall would run through an object.
    ObjectInTheWay,
    /// Nothing at the target to remove.
    NothingThere,
    /// Everything is already as requested.
    NothingToChange,
    /// Refused by a [`BuildRequest`] observer, for example for lack of money.
    Refused(String),
    /// Stairs cannot go here, or this would get in the way of stairs.
    Stairs(StairsRejection),
    /// The object would stand in front of a doorway, on one side or the
    /// other, so nobody could walk through it.
    BlocksDoorway,
    /// Something that blocks movement stands where the doorway would open.
    DoorwayBlocked(String),
    /// A doorway upstairs needs floor to step onto on both sides.
    DoorwayNeedsFloor,
    /// Scenery players cannot place, such as rubble.
    NotBuildable(String),
    /// Work is already planned here. Call the blueprint off first.
    Planned,
}

impl fmt::Display for BuildRejection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BuildRejection::OutOfBounds => write!(f, "Outside the site"),
            BuildRejection::NoSuchLevel(level) => write!(f, "There is no level {level}"),
            BuildRejection::UnknownDefinition(id) => write!(f, "Unknown item `{id}`"),
            BuildRejection::TooLarge => write!(f, "Too large to build at once"),
            BuildRejection::NeedsSupport => write!(f, "Needs floor on the level below"),
            BuildRejection::SupportsFloorAbove => write!(f, "Holds up the floor above"),
            BuildRejection::SupportsObject => write!(f, "Something stands on it"),
            BuildRejection::SupportsWall => write!(f, "Walls stand on it"),
            BuildRejection::NeedsFloor => write!(f, "Needs a floor"),
            BuildRejection::Overlaps(name) => write!(f, "Overlaps {name}"),
            BuildRejection::WallInTheWay => write!(f, "A wall is in the way"),
            BuildRejection::StaffSpaceBlocked => write!(f, "Staff need clear space to stand at this station"),
            BuildRejection::WallBlocksStaffPosition => write!(f, "A wall blocks the staff position"),
            BuildRejection::StaffPositionNeedsFloor => write!(f, "Staff need a floor to stand on"),
            BuildRejection::ObjectInTheWay => write!(f, "An object is in the way"),
            BuildRejection::NothingThere => write!(f, "Nothing to remove"),
            BuildRejection::NothingToChange => write!(f, "Already built"),
            BuildRejection::Refused(reason) => write!(f, "{reason}"),
            BuildRejection::Stairs(reason) => write!(f, "{reason}"),
            BuildRejection::BlocksDoorway => write!(f, "Would block a doorway"),
            BuildRejection::DoorwayBlocked(name) => write!(f, "{name} blocks the doorway"),
            BuildRejection::DoorwayNeedsFloor => {
                write!(f, "A doorway needs floor on both sides")
            }
            BuildRejection::NotBuildable(name) => write!(f, "{name} cannot be built"),
            BuildRejection::Planned => write!(f, "Work is already planned here"),
        }
    }
}

/// One change a command makes.
#[derive(Clone, Debug, PartialEq)]
pub enum BuildChange {
    Floor {
        tile: TilePos,
        floor: FloorId,
    },
    Wall {
        edge: Edge,
        wall: WallId,
    },
    SpawnObject(PlacedObject),
    MoveObject { entity: Entity, source: PlacedObject, object: PlacedObject },
    DespawnObject {
        entity: Entity,
        object: PlacedObject,
    },
    /// Call off a blueprint before it is built, giving back all it cost.
    CancelBlueprint { entity: Entity, refund: i64 },
}

/// The validated result of a command: what it changes and what it costs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BuildPlan {
    pub changes: Vec<BuildChange>,
    /// Credits to charge. Removals cost nothing; refunds are the economy's call.
    pub cost: i64,
    /// Tiles or edges the command covered but cannot change, with the reason.
    pub skipped: Vec<(Target, BuildRejection)>,
}

/// A tile or edge named in [`BuildPlan::skipped`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Tile(TilePos),
    Edge(Edge),
}

impl BuildPlan {
    /// Credits returned by cancelling prepaid work in this command.
    pub fn blueprint_refund(&self) -> i64 {
        self.changes.iter().filter_map(|change| match change {
            BuildChange::CancelBlueprint { refund, .. } => Some(*refund),
            _ => None,
        }).sum()
    }

    /// Whether a tile or edge will be changed, for ghost previews.
    pub fn is_skipped(&self, target: Target) -> bool {
        self.skipped.iter().any(|(t, _)| *t == target)
    }

    fn finish(self) -> Result<Self, BuildRejection> {
        if !self.changes.is_empty() {
            return Ok(self);
        }
        Err(self
            .skipped
            .into_iter()
            .map(|(_, reason)| reason)
            .find(|reason| *reason != BuildRejection::NothingToChange)
            .unwrap_or(BuildRejection::NothingToChange))
    }
}

/// Everything validation reads.
///
/// With `plans`, validation sees the world as it will be once every
/// blueprint is built; read the grid and objects through the context's own
/// methods ([`BuildContext::floor`], [`BuildContext::object_at`] and so on),
/// which lay the plans over `grid` and `objects`.
#[derive(Clone, Copy)]
pub struct BuildContext<'a> {
    pub grid: &'a Grid,
    pub site: &'a Site,
    pub data: &'a GameData,
    pub objects: &'a ObjectIndex,
    pub metas: &'a content::ModelMetas,
    /// Omit this standing object while validating its own move.
    pub moving: Option<Entity>,
    pub plans: Option<&'a Blueprints>,
}

impl<'a> BuildContext<'a> {
    /// Borrows the context from a world. `None` until the site has arrived.
    pub fn from_world(world: &'a World) -> Option<Self> {
        Some(Self {
            grid: world.get_resource::<Grid>()?,
            site: world.get_resource::<Site>()?,
            data: world.get_resource::<GameData>()?,
            objects: world.get_resource::<ObjectIndex>()?,
            moving: None,
            metas: world.get_resource::<content::ModelMetas>()?,
            plans: world.get_resource::<Blueprints>(),
        })
    }

    fn object_name(&self, entity: Entity) -> String {
        self.object(entity)
            .and_then(|object| self.data.object(&object.def))
            .map_or_else(|| "something".to_owned(), |def| def.name.clone())
    }
}

/// Validates a command and lists the changes it would make.
pub fn plan(
    ctx: &BuildContext,
    command: &BuildCommand,
    owner: Option<PlayerId>,
) -> Result<BuildPlan, BuildRejection> {
    let level = command.level();
    if level >= ctx.site.levels {
        return Err(BuildRejection::NoSuchLevel(level));
    }
    match command {
        BuildCommand::PlaceFloor { rect, floor } => {
            let def = ctx
                .data
                .floor(*floor)
                .ok_or_else(|| BuildRejection::UnknownDefinition(format!("floor {}", floor.0)))?;
            if rect.area() > MAX_RECT_AREA {
                return Err(BuildRejection::TooLarge);
            }
            let mut plan = BuildPlan::default();
            for tile in rect.tiles() {
                if ctx.floor_is_planned(tile) {
                    plan.skipped
                        .push((Target::Tile(tile), BuildRejection::Planned));
                    continue;
                }
                match check_floor_placement(ctx, tile, *floor) {
                    Ok(()) => {
                        plan.changes.push(BuildChange::Floor {
                            tile,
                            floor: *floor,
                        });
                        plan.cost += def.cost;
                    }
                    Err(reason) => plan.skipped.push((Target::Tile(tile), reason)),
                }
            }
            plan.finish()
        }
        BuildCommand::RemoveFloor { rect } => {
            if rect.area() > MAX_RECT_AREA {
                return Err(BuildRejection::TooLarge);
            }
            let mut plan = BuildPlan::default();
            for tile in rect.tiles() {
                match check_floor_removal(ctx, tile) {
                    Ok(()) => plan.changes.push(match ctx.planned_floor(tile) {
                        Some(blueprint) => ctx.cancel(blueprint),
                        None => BuildChange::Floor {
                            tile,
                            floor: FloorId::NONE,
                        },
                    }),
                    Err(reason) => plan.skipped.push((Target::Tile(tile), reason)),
                }
            }
            plan.finish()
        }
        BuildCommand::PlaceWalls { run, wall } => {
            let def = ctx
                .data
                .wall(*wall)
                .ok_or_else(|| BuildRejection::UnknownDefinition(format!("wall {}", wall.0)))?;
            if run.len > MAX_RUN_LEN {
                return Err(BuildRejection::TooLarge);
            }
            let mut plan = BuildPlan::default();
            for edge in run.edges() {
                let existing = ctx.plans.and_then(|plans| plans.wall_work(edge));
                let replace = match existing {
                    None => None,
                    Some((entity, BlueprintWork::Wall { wall, .. }))
                        if def.passable && !wall.is_none() && !ctx.data.wall_passable(*wall) =>
                    {
                        Some(entity)
                    }
                    Some(_) => {
                        plan.skipped.push((Target::Edge(edge), BuildRejection::Planned));
                        continue;
                    }
                };
                match check_wall_placement(ctx, edge, *wall) {
                    Ok(()) => {
                        if let Some(entity) = replace {
                            plan.changes.push(ctx.cancel(entity));
                            if ctx.grid.wall(edge) == *wall {
                                continue;
                            }
                        }
                        plan.changes.push(BuildChange::Wall { edge, wall: *wall });
                        plan.cost += def.cost;
                    }
                    Err(reason) => plan.skipped.push((Target::Edge(edge), reason)),
                }
            }
            plan.finish()
        }
        BuildCommand::MoveDoor { from, to } => {
            if from.level != to.level || !ctx.site.contains_edge(*from) || !ctx.site.contains_edge(*to) {
                return Err(BuildRejection::OutOfBounds);
            }
            if ctx.wall_is_planned(*from) || ctx.wall_is_planned(*to) {
                return Err(BuildRejection::Planned);
            }
            if !ctx.is_doorway(*from) {
                return Err(BuildRejection::Refused("Choose a built doorway to move".into()));
            }
            if ctx.is_doorway(*to) {
                return Err(BuildRejection::NothingToChange);
            }
            let door = ctx.wall(*from);
            let replacement = ctx.wall(*to);
            check_wall_placement(ctx, *to, door)?;
            if !replacement.is_none() {
                check_wall_placement(ctx, *from, replacement)?;
            }
            Ok(BuildPlan {
                changes: vec![BuildChange::Wall { edge: *from, wall: replacement },
                              BuildChange::Wall { edge: *to, wall: door }],
                ..Default::default()
            })
        }
        BuildCommand::RemoveWalls { run } => {
            if run.len > MAX_RUN_LEN {
                return Err(BuildRejection::TooLarge);
            }
            let mut plan = BuildPlan::default();
            for edge in run.edges() {
                if let Some((entity, BlueprintWork::MoveDoor { .. })) =
                    ctx.plans.and_then(|plans| plans.wall_work(edge))
                {
                    // Either endpoint cancels the same job, even the edge that
                    // would become empty. A drag can cover both endpoints.
                    let cancel = ctx.cancel(entity);
                    if !plan.changes.contains(&cancel) {
                        plan.changes.push(cancel);
                    }
                } else if ctx.has_wall(edge) {
                    plan.changes.push(match ctx.planned_wall(edge) {
                        Some(blueprint) => ctx.cancel(blueprint),
                        None => BuildChange::Wall {
                            edge,
                            wall: WallId::NONE,
                        },
                    });
                } else {
                    plan.skipped
                        .push((Target::Edge(edge), BuildRejection::NothingThere));
                }
            }
            plan.finish()
        }
        BuildCommand::PlaceObject {
            def,
            origin,
            rotation,
        } => {
            let def = ctx
                .data
                .object(def)
                .ok_or_else(|| BuildRejection::UnknownDefinition(def.clone()))?;
            // Scenery is the server's to place; players can only clear it.
            if owner.is_some() && !def.buildable {
                return Err(BuildRejection::NotBuildable(def.name.clone()));
            }
            let object = PlacedObject::new(def, *origin, *rotation, owner);
            check_object_placement(ctx, &object)?;
            let mut changes = Vec::new();
            if def.kind == ObjectKind::Stairs {
                // The stairwell is cut in the same command.
                for tile in check_stairs_placement(ctx, &object)? {
                    changes.push(BuildChange::Floor {
                        tile,
                        floor: FloorId::NONE,
                    });
                }
            }
            changes.push(BuildChange::SpawnObject(object));
            Ok(BuildPlan {
                changes,
                cost: def.cost,
                skipped: Vec::new(),
            })
        }
        BuildCommand::MoveObject { source, origin, rotation } => {
            let entity = ctx.objects.at(source.origin, source.layer)
                .filter(|entity| ctx.objects.get(*entity) == Some(source))
                .ok_or(BuildRejection::NothingThere)?;
            if ctx.plans.is_some_and(|p| p.move_of(source).is_some() || p.demolition_of(source).is_some()) {
                return Err(BuildRejection::Planned);
            }
            let def = ctx.data.object(&source.def).filter(|d| d.movable_equipment())
                .ok_or_else(|| BuildRejection::Refused("Select movable equipment".into()))?;
            let object = PlacedObject::new(def, *origin, *rotation, source.owner);
            if object == *source {
                return Err(BuildRejection::NothingToChange);
            }
            check_object_placement(&BuildContext { moving: Some(entity), ..*ctx }, &object)?;
            Ok(BuildPlan {
                changes: vec![BuildChange::MoveObject { entity, source: source.clone(), object }],
                ..Default::default()
            })
        }
        BuildCommand::RemoveObject { tile } => {
            // Through the plans, so a planned object is found as its
            // blueprint and bulldozing it calls the blueprint off.
            let entity = ctx
                .top_object_at(*tile)
                .ok_or(BuildRejection::NothingThere)?;
            let object = ctx
                .object(entity)
                .cloned()
                .ok_or(BuildRejection::NothingThere)?;
            if ctx.is_stairs(&object) {
                check_stairs_removal(
                    ctx,
                    StairsRef {
                        entity,
                        layout: protocol::build::StairsLayout::of(&object),
                    },
                )?;
            }
            let change = if let Some(pending) = ctx.plans.and_then(|p| p.move_of(&object)) {
                ctx.cancel(pending)
            } else if ctx.is_blueprint(entity) {
                ctx.cancel(entity)
            } else {
                BuildChange::DespawnObject { entity, object }
            };
            Ok(BuildPlan {
                changes: vec![change],
                cost: 0,
                skipped: Vec::new(),
            })
        }
    }
}

/// Whether `floor` can be laid on `tile`.
pub fn check_floor_placement(
    ctx: &BuildContext,
    tile: TilePos,
    floor: FloorId,
) -> Result<(), BuildRejection> {
    if !ctx.site.contains(tile) {
        return Err(BuildRejection::OutOfBounds);
    }
    if tile.level > 0 && !ctx.has_floor(tile.with_level(tile.level - 1)) {
        return Err(BuildRejection::NeedsSupport);
    }
    if ctx.stairs_below(tile).is_some() {
        return Err(StairsRejection::Stairwell.into());
    }
    if ctx.floor(tile) == floor {
        return Err(BuildRejection::NothingToChange);
    }
    Ok(())
}

/// Whether the floor can be taken off `tile`.
pub fn check_floor_removal(ctx: &BuildContext, tile: TilePos) -> Result<(), BuildRejection> {
    if !ctx.site.contains(tile) {
        return Err(BuildRejection::OutOfBounds);
    }
    if !ctx.has_floor(tile) {
        return Err(BuildRejection::NothingToChange);
    }
    if tile.level + 1 < ctx.site.levels && ctx.has_floor(tile.with_level(tile.level + 1)) {
        return Err(BuildRejection::SupportsFloorAbove);
    }
    if tile.level > 0 && !ctx.stairs_ending_at(tile).is_empty() {
        return Err(StairsRejection::ServesStairs.into());
    }
    if tile.level > 0 {
        if staff_space::station_needs_tile(ctx, tile) {
            return Err(BuildRejection::StaffPositionNeedsFloor);
        }
        if ctx.top_object_at(tile).is_some() {
            return Err(BuildRejection::SupportsObject);
        }
        // Conservative: upper-level walls need floor on one side, so keep
        // floor under any wall. Remove the walls first.
        if tile.edges().into_iter().any(|edge| ctx.has_wall(edge)) {
            return Err(BuildRejection::SupportsWall);
        }
    }
    Ok(())
}

/// Whether `wall` can stand on `edge`, replacing whatever wall or doorway
/// is there. On upper levels it needs floor on one side, or a stairwell,
/// whose stairs hold up the walls along it.
///
/// A doorway (a passable wall type) also needs both sides open to step
/// onto: no movement-blocking object on either tile, and floor on both on an
/// upper level. The one exception is the foot or top of stairs, where the
/// walk up passes through the doorway. Unlike a wall, a doorway may stand
/// across the foot or the top of stairs; neither may cross a stairwell.
pub fn check_wall_placement(
    ctx: &BuildContext,
    edge: Edge,
    wall: WallId,
) -> Result<(), BuildRejection> {
    if !ctx.site.contains_edge(edge) {
        return Err(BuildRejection::OutOfBounds);
    }
    if !ctx.wall_supported(edge) {
        return Err(BuildRejection::NeedsFloor);
    }
    if ctx.splits_object(edge) {
        return Err(BuildRejection::ObjectInTheWay);
    }
    if staff_space::wall_blocks_station(ctx, edge) {
        return Err(BuildRejection::WallBlocksStaffPosition);
    }
    if ctx.wall_blocks_stairs(edge, wall) {
        return Err(StairsRejection::BlocksStairs.into());
    }
    if ctx.data.wall_passable(wall) {
        ctx.check_doorway_sides(edge)?;
    }
    if ctx.wall(edge) == wall {
        return Err(BuildRejection::NothingToChange);
    }
    Ok(())
}

impl BuildContext<'_> {
    /// Whether a doorway stands on `edge`.
    pub fn is_doorway(&self, edge: Edge) -> bool {
        self.data.wall_passable(self.wall(edge))
    }

    /// Whether a solid wall, not a doorway, stands on `edge`.
    pub fn has_solid_wall(&self, edge: Edge) -> bool {
        self.has_wall(edge) && !self.is_doorway(edge)
    }

    /// Both sides of a doorway on `edge` can be stepped onto (see
    /// [`check_wall_placement`]).
    fn check_doorway_sides(&self, edge: Edge) -> Result<(), BuildRejection> {
        if self.is_stairs_end(edge) {
            return Ok(());
        }
        for tile in edge.tiles() {
            if let Some(name) = stairs::blocker_at(self, tile) {
                return Err(BuildRejection::DoorwayBlocked(name));
            }
            if tile.level > 0 && !self.has_floor(tile) {
                return Err(BuildRejection::DoorwayNeedsFloor);
            }
        }
        Ok(())
    }

    /// Whether a movement-blocking `object` would stand against a doorway:
    /// one is on an edge of its footprint. A doorway across the foot of
    /// stairs being placed is their way in and is fine.
    fn object_blocks_doorway(&self, object: &PlacedObject) -> bool {
        if !self.blocks_movement(object) {
            return false;
        }
        let rect = footprint_rect(object.origin, object.size);
        let foot: Vec<Edge> = if self.is_stairs(object) {
            protocol::build::StairsLayout::of(object)
                .front_edges()
                .collect()
        } else {
            Vec::new()
        };
        rect.tiles().any(|tile| {
            tile.edges().into_iter().any(|edge| {
                let [a, b] = edge.tiles();
                let boundary = rect.contains(a) != rect.contains(b);
                boundary && !foot.contains(&edge) && self.is_doorway(edge)
            })
        })
    }
}

/// Whether `object` fits: inside the site, on floor if upstairs, not
/// overlapping another object on its layer, with no wall through it, and,
/// if it blocks movement, not on the entry or landing of stairs nor against
/// a doorway. Stairs themselves also need [`check_stairs_placement`].
pub fn check_object_placement(
    ctx: &BuildContext,
    object: &PlacedObject,
) -> Result<(), BuildRejection> {
    let rect = footprint_rect(object.origin, object.size);
    for tile in rect.tiles() {
        if !ctx.site.contains(tile) {
            return Err(BuildRejection::OutOfBounds);
        }
        if tile.level > 0 && !ctx.has_floor(tile) {
            return Err(BuildRejection::NeedsFloor);
        }
        if let Some(other) = ctx.object_at(tile, object.layer) {
            return Err(BuildRejection::Overlaps(ctx.object_name(other)));
        }
    }
    if rect.interior_edges().any(|edge| ctx.has_wall(edge)) {
        return Err(BuildRejection::WallInTheWay);
    }
    if stairs::object_blocks_stairs(ctx, object) {
        return Err(StairsRejection::BlocksStairs.into());
    }
    staff_space::check_station(ctx, object)?;
    if ctx.object_blocks_doorway(object) {
        return Err(BuildRejection::BlocksDoorway);
    }
    Ok(())
}

/// Triggered on the server for each valid command, before it is applied.
/// Observers may refuse it with [`BuildRequest::refuse`].
///
/// The economy hook: check that the player can pay [`BuildRequest::cost`].
#[derive(Event, Debug)]
pub struct BuildRequest {
    pub client: ClientId,
    /// The sender's player entity, if it has one.
    pub player: Option<Entity>,
    pub owner: Option<PlayerId>,
    pub command: BuildCommand,
    pub plan: BuildPlan,
    refusal: Option<String>,
}

impl BuildRequest {
    pub fn cost(&self) -> i64 {
        self.plan.cost
    }

    /// Refuses the command. The reason is shown to the player.
    pub fn refuse(&mut self, reason: impl Into<String>) {
        self.refusal.get_or_insert_with(|| reason.into());
    }

    pub fn refusal(&self) -> Option<&str> {
        self.refusal.as_deref()
    }
}

/// Triggered on the server after a command has been applied, or, with
/// [`Construction::Staffed`], laid out as blueprints.
///
/// The economy hook: charge [`BuildApplied::cost`] and record ownership here.
#[derive(Event, Debug, Clone)]
pub struct BuildApplied {
    pub client: ClientId,
    pub player: Option<Entity>,
    pub owner: Option<PlayerId>,
    pub command: BuildCommand,
    pub cost: i64,
    pub changes: Vec<BuildChange>,
    /// Entities spawned for [`BuildChange::SpawnObject`], in order; with
    /// staffed construction, the blueprints spawned.
    pub spawned: Vec<Entity>,
}

/// Applies build commands one at a time, so each sees the result of the last.
fn process_build_commands(world: &mut World) {
    let received: Vec<FromClient<BuildCommand>> = world
        .resource_mut::<Messages<FromClient<BuildCommand>>>()
        .drain()
        .collect();
    for FromClient { client_id, message } in received {
        let player = client_id
            .entity()
            .filter(|&entity| world.get::<Player>(entity).is_some());
        let owner = player.and_then(|entity| world.get::<Player>(entity).map(|p| p.id));
        let result = match BuildContext::from_world(world) {
            Some(ctx) => plan(&ctx, &message, owner),
            None => Err(BuildRejection::Refused("The site is not ready".into())),
        };
        let plan = match result {
            Ok(plan) => plan,
            Err(reason) => {
                debug!("rejected {message:?}: {reason}");
                send_rejection(world, client_id, reason.to_string());
                continue;
            }
        };
        let mut request = BuildRequest {
            client: client_id,
            player,
            owner,
            command: message,
            plan,
            refusal: None,
        };
        world.trigger_ref(&mut request);
        if let Some(reason) = request.refusal {
            send_rejection(world, client_id, reason);
            continue;
        }
        let staffed = world.get_resource::<Construction>() == Some(&Construction::Staffed);
        let spawned = if staffed || matches!(request.command, BuildCommand::MoveObject { .. }) {
            queue_plan(world, &request.command, &request.plan, owner)
        } else {
            apply_plan(world, &request.plan)
        };
        debug!(
            "applied {:?}: {} changes, cost {}",
            request.command,
            request.plan.changes.len(),
            request.plan.cost
        );
        world.trigger(BuildApplied {
            client: client_id,
            player,
            owner,
            command: request.command,
            cost: request.plan.cost,
            changes: request.plan.changes,
            spawned,
        });
    }
}

/// A technician finished moving an existing piece of equipment.
#[derive(Event)]
pub struct EquipmentMoved(pub Entity);

/// Applies a validated plan to the world. Returns spawned object entities.
pub fn apply_plan(world: &mut World, plan: &BuildPlan) -> Vec<Entity> {
    let mut spawned = Vec::new();
    for change in &plan.changes {
        match change {
            BuildChange::Floor { tile, floor } => {
                world.resource_mut::<Grid>().set_floor(*tile, *floor);
            }
            BuildChange::Wall { edge, wall } => {
                world.resource_mut::<Grid>().set_wall(*edge, *wall);
            }
            BuildChange::SpawnObject(object) => {
                spawned.push(world.spawn((object.clone(), Replicated)).id());
            }
            BuildChange::MoveObject { entity, object, .. } => {
                world.entity_mut(*entity).insert(object.clone());
                world.trigger(EquipmentMoved(*entity));
            }
            BuildChange::DespawnObject { entity, .. } => {
                world.despawn(*entity);
            }
            BuildChange::CancelBlueprint { entity, .. } => {
                if world.get::<Blueprint>(*entity).is_some() {
                    world.despawn(*entity);
                }
            }
        }
    }
    spawned
}

fn send_rejection(world: &mut World, client: ClientId, reason: String) {
    world.write_message(ToClients {
        targets: SendTargets::Single(client),
        message: CommandRejected { reason },
    });
}

#[cfg(test)]
mod tests;
