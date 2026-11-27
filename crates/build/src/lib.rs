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

use std::collections::HashMap;
use std::fmt;

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use grid::Grid;
use net::is_server;
use protocol::build::{BuildCommand, FloorId, PlacedObject, WallId, footprint_rect};
use protocol::coords::{Edge, Level, TilePos};
use protocol::defs::{GameData, ObjectLayer};
use protocol::feedback::CommandRejected;
use protocol::players::{Player, PlayerId};
use protocol::site::Site;

/// Largest floor rectangle one command may cover.
pub const MAX_RECT_AREA: usize = 64 * 64;
/// Longest wall run one command may cover.
pub const MAX_RUN_LEN: u16 = 256;

pub struct BuildPlugin;

impl Plugin for BuildPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ObjectIndex>()
            .replicate::<PlacedObject>()
            .add_client_message::<BuildCommand>(Channel::Ordered)
            .add_observer(index_inserted_object)
            .add_observer(unindex_removed_object)
            .add_systems(Update, process_build_commands.run_if(is_server));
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

    /// Whether `edge` runs through the middle of an object, so no wall can stand there.
    pub fn splits_object(&self, edge: Edge) -> bool {
        let [a, b] = edge.tiles();
        [ObjectLayer::Standard, ObjectLayer::Ground]
            .into_iter()
            .any(|layer| self.at(a, layer).is_some() && self.at(a, layer) == self.at(b, layer))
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
    /// The wall would run through an object.
    ObjectInTheWay,
    /// Nothing at the target to remove.
    NothingThere,
    /// Everything is already as requested.
    NothingToChange,
    /// Refused by a [`BuildRequest`] observer, for example for lack of money.
    Refused(String),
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
            BuildRejection::ObjectInTheWay => write!(f, "An object is in the way"),
            BuildRejection::NothingThere => write!(f, "Nothing to remove"),
            BuildRejection::NothingToChange => write!(f, "Already built"),
            BuildRejection::Refused(reason) => write!(f, "{reason}"),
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
    DespawnObject {
        entity: Entity,
        object: PlacedObject,
    },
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
pub struct BuildContext<'a> {
    pub grid: &'a Grid,
    pub site: &'a Site,
    pub data: &'a GameData,
    pub objects: &'a ObjectIndex,
}

impl<'a> BuildContext<'a> {
    /// Borrows the context from a world. `None` until the site has arrived.
    pub fn from_world(world: &'a World) -> Option<Self> {
        Some(Self {
            grid: world.get_resource::<Grid>()?,
            site: world.get_resource::<Site>()?,
            data: world.get_resource::<GameData>()?,
            objects: world.get_resource::<ObjectIndex>()?,
        })
    }

    fn object_name(&self, entity: Entity) -> String {
        self.objects
            .get(entity)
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
                    Ok(()) => plan.changes.push(BuildChange::Floor {
                        tile,
                        floor: FloorId::NONE,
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
                match check_wall_placement(ctx, edge, *wall) {
                    Ok(()) => {
                        plan.changes.push(BuildChange::Wall { edge, wall: *wall });
                        plan.cost += def.cost;
                    }
                    Err(reason) => plan.skipped.push((Target::Edge(edge), reason)),
                }
            }
            plan.finish()
        }
        BuildCommand::RemoveWalls { run } => {
            if run.len > MAX_RUN_LEN {
                return Err(BuildRejection::TooLarge);
            }
            let mut plan = BuildPlan::default();
            for edge in run.edges() {
                if ctx.grid.has_wall(edge) {
                    plan.changes.push(BuildChange::Wall {
                        edge,
                        wall: WallId::NONE,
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
            let object = PlacedObject {
                def: def.id.clone(),
                origin: *origin,
                rotation: *rotation,
                size: def.footprint().rotated(*rotation),
                layer: def.layer,
                owner,
            };
            check_object_placement(ctx, &object)?;
            Ok(BuildPlan {
                changes: vec![BuildChange::SpawnObject(object)],
                cost: def.cost,
                skipped: Vec::new(),
            })
        }
        BuildCommand::RemoveObject { tile } => {
            let entity = ctx
                .objects
                .top_at(*tile)
                .ok_or(BuildRejection::NothingThere)?;
            let object = ctx
                .objects
                .get(entity)
                .cloned()
                .ok_or(BuildRejection::NothingThere)?;
            Ok(BuildPlan {
                changes: vec![BuildChange::DespawnObject { entity, object }],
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
    if tile.level > 0 && !ctx.grid.has_floor(tile.with_level(tile.level - 1)) {
        return Err(BuildRejection::NeedsSupport);
    }
    if ctx.grid.floor(tile) == floor {
        return Err(BuildRejection::NothingToChange);
    }
    Ok(())
}

/// Whether the floor can be taken off `tile`.
pub fn check_floor_removal(ctx: &BuildContext, tile: TilePos) -> Result<(), BuildRejection> {
    if !ctx.site.contains(tile) {
        return Err(BuildRejection::OutOfBounds);
    }
    if !ctx.grid.has_floor(tile) {
        return Err(BuildRejection::NothingToChange);
    }
    if tile.level + 1 < ctx.site.levels && ctx.grid.has_floor(tile.with_level(tile.level + 1)) {
        return Err(BuildRejection::SupportsFloorAbove);
    }
    if tile.level > 0 {
        if ctx.objects.top_at(tile).is_some() {
            return Err(BuildRejection::SupportsObject);
        }
        // Conservative: upper-level walls need floor on one side, so keep
        // floor under any wall. Remove the walls first.
        if tile.edges().into_iter().any(|edge| ctx.grid.has_wall(edge)) {
            return Err(BuildRejection::SupportsWall);
        }
    }
    Ok(())
}

/// Whether `wall` can stand on `edge`.
pub fn check_wall_placement(
    ctx: &BuildContext,
    edge: Edge,
    wall: WallId,
) -> Result<(), BuildRejection> {
    if !ctx.site.contains_edge(edge) {
        return Err(BuildRejection::OutOfBounds);
    }
    let [a, b] = edge.tiles();
    if edge.level > 0 && !ctx.grid.has_floor(a) && !ctx.grid.has_floor(b) {
        return Err(BuildRejection::NeedsFloor);
    }
    if ctx.objects.splits_object(edge) {
        return Err(BuildRejection::ObjectInTheWay);
    }
    if ctx.grid.wall(edge) == wall {
        return Err(BuildRejection::NothingToChange);
    }
    Ok(())
}

/// Whether `object` fits: inside the site, on floor if upstairs, not
/// overlapping another object on its layer, and with no wall through it.
pub fn check_object_placement(
    ctx: &BuildContext,
    object: &PlacedObject,
) -> Result<(), BuildRejection> {
    let rect = footprint_rect(object.origin, object.size);
    for tile in rect.tiles() {
        if !ctx.site.contains(tile) {
            return Err(BuildRejection::OutOfBounds);
        }
        if tile.level > 0 && !ctx.grid.has_floor(tile) {
            return Err(BuildRejection::NeedsFloor);
        }
        if let Some(other) = ctx.objects.at(tile, object.layer) {
            return Err(BuildRejection::Overlaps(ctx.object_name(other)));
        }
    }
    if rect.interior_edges().any(|edge| ctx.grid.has_wall(edge)) {
        return Err(BuildRejection::WallInTheWay);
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

/// Triggered on the server after a command has been applied.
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
    /// Entities spawned for [`BuildChange::SpawnObject`], in order.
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
        let spawned = apply_plan(world, &request.plan);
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
            BuildChange::DespawnObject { entity, .. } => {
                world.despawn(*entity);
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
