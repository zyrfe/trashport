//! Room commands: validation, the request hook, and how the server applies
//! them.
//!
//! The server processes [`RoomCommand`]s one at a time, in order, in
//! [`crate::RoomsSystems::Commands`] (`PostUpdate`, after build commands):
//!
//! 1. [`plan`] validates the command and lists what it changes and what it
//!    costs. Designation is all or nothing: every tile must have floor and
//!    be in no other room.
//! 2. [`RoomRequest`] is triggered. Observers can refuse it: research gating
//!    room types by port class, the economy checking the wallet for
//!    [`RoomPlan::cost`].
//! 3. The plan is applied to the room map and records.
//! 4. [`RoomApplied`] is triggered: the hook for charging.

use std::collections::BTreeSet;
use std::fmt;

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use build::Blueprints;
use grid::Grid;
use protocol::coords::{Level, TilePos, TileRect};
use protocol::defs::GameData;
use protocol::feedback::CommandRejected;
use protocol::players::{Player, PlayerId};
use protocol::rooms::{
    MAX_ROOM_NAME, RoomChange, RoomChanged, RoomCommand, RoomEntrances, RoomId, RoomStats,
    RoomStatus, RoomTypeDef,
};
use protocol::site::Site;

use crate::map::RoomMap;
use crate::registry::{RoomInputs, RoomRecord, Rooms};
use crate::shape;
use crate::status::FreshRooms;

/// Largest rectangle one command may cover, as for floors.
pub const MAX_RECT_AREA: usize = build::MAX_RECT_AREA;
/// Most tiles one room may have.
pub const MAX_ROOM_TILES: usize = 128 * 128;

/// Why a room command cannot be carried out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoomRejection {
    NoSuchLevel(Level),
    OutOfBounds,
    TooLarge,
    UnknownType(String),
    NoSuchRoom,
    /// The rectangle is on another level from the room.
    WrongLevel,
    /// This many tiles have no floor.
    NeedsFloor(usize),
    /// Another room, by name, already has some of the tiles.
    Overlaps(String),
    /// The added tiles do not touch the room.
    NotTouching,
    /// The room, by name, would be left in pieces.
    WouldSplit(String),
    /// None of the rectangle is in the room.
    NothingThere,
    NothingToChange,
    BadName,
    /// Refused by a [`RoomRequest`] observer.
    Refused(String),
}

impl fmt::Display for RoomRejection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RoomRejection::NoSuchLevel(level) => write!(f, "There is no level {level}"),
            RoomRejection::OutOfBounds => write!(f, "Outside the site"),
            RoomRejection::TooLarge => write!(f, "Too large for one room"),
            RoomRejection::UnknownType(kind) => write!(f, "Unknown room type `{kind}`"),
            RoomRejection::NoSuchRoom => write!(f, "That room is gone"),
            RoomRejection::WrongLevel => write!(f, "A room stays on one level"),
            RoomRejection::NeedsFloor(1) => write!(f, "Needs floor first: 1 tile is bare"),
            RoomRejection::NeedsFloor(n) => write!(f, "Needs floor first: {n} tiles are bare"),
            RoomRejection::Overlaps(name) => write!(f, "Overlaps {name}"),
            RoomRejection::NotTouching => write!(f, "Must touch the room it adds to"),
            RoomRejection::WouldSplit(name) => write!(f, "That would split {name} in two"),
            RoomRejection::NothingThere => write!(f, "None of that is part of the room"),
            RoomRejection::NothingToChange => write!(f, "Nothing to change"),
            RoomRejection::BadName => {
                write!(f, "A name needs 1 to {MAX_ROOM_NAME} letters")
            }
            RoomRejection::Refused(reason) => write!(f, "{reason}"),
        }
    }
}

/// What a command does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RoomAction {
    Create,
    Extend,
    Shrink,
    Retype,
    Rename,
    /// Deleted, by command or by shrinking it to nothing.
    Delete,
}

/// The validated result of a room command.
#[derive(Clone, Debug, PartialEq)]
pub struct RoomPlan {
    pub action: RoomAction,
    /// The room acted on; `None` for a new one, whose id is given on apply.
    pub room: Option<RoomId>,
    /// The room's type after the command.
    pub kind: String,
    /// The room's name after the command.
    pub name: String,
    /// Tiles the command adds to the room, in `TilePos` order.
    pub add: Vec<TilePos>,
    /// Tiles it takes out, in `TilePos` order.
    pub remove: Vec<TilePos>,
    /// Designation cost: the type's `cost_per_tile` for each added tile, or
    /// for every tile when the type changes. Charging it is the economy's
    /// call, in [`RoomRequest`] and [`RoomApplied`].
    pub cost: i64,
}

/// Everything validation reads.
pub struct RoomContext<'a> {
    pub grid: &'a Grid,
    /// Floor laid out but not yet built counts as floor: a room can be
    /// designated on it straight away.
    pub plans: Option<&'a Blueprints>,
    pub site: &'a Site,
    pub data: &'a GameData,
    pub map: &'a RoomMap,
    pub rooms: &'a Rooms,
}

impl<'a> RoomContext<'a> {
    /// Borrows the context from a world. `None` until the site exists.
    pub fn from_world(world: &'a World) -> Option<Self> {
        Some(Self {
            grid: world.get_resource::<Grid>()?,
            plans: world.get_resource::<Blueprints>(),
            site: world.get_resource::<Site>()?,
            data: world.get_resource::<GameData>()?,
            map: world.get_resource::<RoomMap>()?,
            rooms: world.get_resource::<Rooms>()?,
        })
    }

    fn room(&self, id: RoomId) -> Result<&'a RoomRecord, RoomRejection> {
        self.rooms.get(id).ok_or(RoomRejection::NoSuchRoom)
    }

    fn room_type(&self, kind: &str) -> Result<&'a RoomTypeDef, RoomRejection> {
        self.data
            .room_type(kind)
            .ok_or_else(|| RoomRejection::UnknownType(kind.to_owned()))
    }

    fn room_name(&self, id: RoomId) -> String {
        self.rooms
            .get(id)
            .map_or_else(|| "another room".to_owned(), |r| r.name().to_owned())
    }
}

/// Whether `tile` has floor or will have once its blueprints are built.
/// Floor marked to come up does not count.
pub fn floored(grid: &Grid, plans: Option<&Blueprints>, tile: TilePos) -> bool {
    plans
        .and_then(|plans| plans.floor(tile))
        .map_or_else(|| grid.has_floor(tile), |(floor, _)| !floor.is_none())
}

/// Whether `tile` can join a room: inside the site, floored (or about to
/// be, see [`floored`]), and in no room but `joining`. For the client's
/// ghost preview of the room tool, which can run it against its mirrored
/// grid and room map.
pub fn check_tile(
    grid: &Grid,
    plans: Option<&Blueprints>,
    site: &Site,
    map: &RoomMap,
    tile: TilePos,
    joining: Option<RoomId>,
) -> Result<(), RoomRejection> {
    if !site.contains(tile) {
        return Err(RoomRejection::OutOfBounds);
    }
    if !floored(grid, plans, tile) {
        return Err(RoomRejection::NeedsFloor(1));
    }
    match map.at(tile) {
        Some(other) if Some(other) != joining => {
            Err(RoomRejection::Overlaps("another room".to_owned()))
        }
        _ => Ok(()),
    }
}

/// Validates a command and works out what it would change.
pub fn plan(ctx: &RoomContext, command: &RoomCommand) -> Result<RoomPlan, RoomRejection> {
    match command {
        RoomCommand::Designate { rect, kind, name } => {
            let def = ctx.room_type(kind)?;
            check_rect(ctx, *rect)?;
            let tiles = claimable(ctx, *rect, None)?;
            let name = match name {
                Some(name) => clean_name(name).ok_or(RoomRejection::BadName)?,
                None => default_name(ctx.rooms, def),
            };
            Ok(RoomPlan {
                action: RoomAction::Create,
                room: None,
                kind: def.id.clone(),
                name,
                cost: def.cost_per_tile.saturating_mul(tiles.len() as i64),
                add: tiles,
                remove: Vec::new(),
            })
        }
        RoomCommand::Extend { room, rect } => {
            let record = ctx.room(*room)?;
            if rect.level != record.level() {
                return Err(RoomRejection::WrongLevel);
            }
            check_rect(ctx, *rect)?;
            let add = claimable(ctx, *rect, Some(*room))?;
            if add.is_empty() {
                return Err(RoomRejection::NothingToChange);
            }
            if record.tile_count() + add.len() > MAX_ROOM_TILES {
                return Err(RoomRejection::TooLarge);
            }
            let mut union: BTreeSet<TilePos> = record.tiles().collect();
            union.extend(add.iter().copied());
            if !shape::is_connected(&union) {
                return Err(RoomRejection::NotTouching);
            }
            let cost = ctx
                .data
                .room_type(record.kind())
                .map_or(0, |def| def.cost_per_tile)
                .saturating_mul(add.len() as i64);
            Ok(RoomPlan {
                action: RoomAction::Extend,
                room: Some(*room),
                kind: record.kind().to_owned(),
                name: record.name().to_owned(),
                add,
                remove: Vec::new(),
                cost,
            })
        }
        RoomCommand::Shrink { room, rect } => {
            let record = ctx.room(*room)?;
            if rect.area() > MAX_RECT_AREA {
                return Err(RoomRejection::TooLarge);
            }
            let remove: Vec<TilePos> = rect.tiles().filter(|t| record.contains(*t)).collect();
            if remove.is_empty() {
                return Err(RoomRejection::NothingThere);
            }
            let action = if remove.len() == record.tile_count() {
                RoomAction::Delete
            } else {
                let mut left: BTreeSet<TilePos> = record.tiles().collect();
                for tile in &remove {
                    left.remove(tile);
                }
                if !shape::is_connected(&left) {
                    return Err(RoomRejection::WouldSplit(record.name().to_owned()));
                }
                RoomAction::Shrink
            };
            Ok(RoomPlan {
                action,
                room: Some(*room),
                kind: record.kind().to_owned(),
                name: record.name().to_owned(),
                add: Vec::new(),
                remove,
                cost: 0,
            })
        }
        RoomCommand::SetType { room, kind } => {
            let record = ctx.room(*room)?;
            let def = ctx.room_type(kind)?;
            if record.kind() == def.id {
                return Err(RoomRejection::NothingToChange);
            }
            Ok(RoomPlan {
                action: RoomAction::Retype,
                room: Some(*room),
                kind: def.id.clone(),
                name: record.name().to_owned(),
                add: Vec::new(),
                remove: Vec::new(),
                cost: def
                    .cost_per_tile
                    .saturating_mul(record.tile_count() as i64),
            })
        }
        RoomCommand::Rename { room, name } => {
            let record = ctx.room(*room)?;
            let name = clean_name(name).ok_or(RoomRejection::BadName)?;
            if name == record.name() {
                return Err(RoomRejection::NothingToChange);
            }
            Ok(RoomPlan {
                action: RoomAction::Rename,
                room: Some(*room),
                kind: record.kind().to_owned(),
                name,
                add: Vec::new(),
                remove: Vec::new(),
                cost: 0,
            })
        }
        RoomCommand::Delete { room } => {
            let record = ctx.room(*room)?;
            Ok(RoomPlan {
                action: RoomAction::Delete,
                room: Some(*room),
                kind: record.kind().to_owned(),
                name: record.name().to_owned(),
                add: Vec::new(),
                remove: record.tiles().collect(),
                cost: 0,
            })
        }
    }
}

fn check_rect(ctx: &RoomContext, rect: TileRect) -> Result<(), RoomRejection> {
    if !ctx.site.has_level(rect.level) {
        return Err(RoomRejection::NoSuchLevel(rect.level));
    }
    if rect.area() > MAX_RECT_AREA {
        return Err(RoomRejection::TooLarge);
    }
    Ok(())
}

/// The tiles of `rect` that would join `joining` (or a new room): every
/// tile must be in the site, floored, and in no other room. Tiles already in
/// `joining` are left out.
fn claimable(
    ctx: &RoomContext,
    rect: TileRect,
    joining: Option<RoomId>,
) -> Result<Vec<TilePos>, RoomRejection> {
    let mut tiles = Vec::with_capacity(rect.area());
    let mut bare = 0;
    for tile in rect.tiles() {
        if !ctx.site.contains(tile) {
            return Err(RoomRejection::OutOfBounds);
        }
        match ctx.map.at(tile) {
            Some(id) if Some(id) == joining => continue,
            Some(id) => return Err(RoomRejection::Overlaps(ctx.room_name(id))),
            None => {}
        }
        if !floored(ctx.grid, ctx.plans, tile) {
            bare += 1;
        }
        tiles.push(tile);
    }
    if bare > 0 {
        return Err(RoomRejection::NeedsFloor(bare));
    }
    tiles.sort_unstable();
    Ok(tiles)
}

/// A name with its ends trimmed, if it is 1 to [`MAX_ROOM_NAME`] printable
/// characters.
pub fn clean_name(name: &str) -> Option<String> {
    let name = name.trim();
    let len = name.chars().count();
    ((1..=MAX_ROOM_NAME).contains(&len) && !name.chars().any(char::is_control))
        .then(|| name.to_owned())
}

/// The first of the type's names no room has, or "<type name> <n>".
pub fn default_name(rooms: &Rooms, def: &RoomTypeDef) -> String {
    let used: BTreeSet<&str> = rooms.iter().map(|r| r.name()).collect();
    if let Some(name) = def.names.iter().find(|name| !used.contains(name.as_str())) {
        return name.clone();
    }
    (1..)
        .map(|n| format!("{} {n}", def.name))
        .find(|name| !used.contains(name.as_str()))
        .expect("some number is free")
}

/// Triggered on the server for each valid room command, before it is
/// applied. Observers may refuse it with [`RoomRequest::refuse`].
///
/// The hook for research (gate [`RoomPlan::kind`] by port class) and the
/// economy (check the wallet can pay [`RoomRequest::cost`]).
#[derive(Event, Debug)]
pub struct RoomRequest {
    pub client: ClientId,
    /// The sender's player entity, if it has one.
    pub player: Option<Entity>,
    pub owner: Option<PlayerId>,
    pub command: RoomCommand,
    pub plan: RoomPlan,
    refusal: Option<String>,
}

impl RoomRequest {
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

/// Triggered on the server after a room command has been applied.
///
/// The economy hook: charge [`RoomApplied::cost`] here.
#[derive(Event, Debug, Clone)]
pub struct RoomApplied {
    pub client: ClientId,
    pub player: Option<Entity>,
    pub owner: Option<PlayerId>,
    pub command: RoomCommand,
    pub plan: RoomPlan,
    /// The room acted on, or the new room.
    pub room: RoomId,
    /// Its entity; `None` once deleted.
    pub entity: Option<Entity>,
    pub cost: i64,
}

/// Applies room commands one at a time, so each sees the result of the last.
pub(crate) fn process_room_commands(world: &mut World) {
    let received: Vec<FromClient<RoomCommand>> = world
        .resource_mut::<Messages<FromClient<RoomCommand>>>()
        .drain()
        .collect();
    for FromClient { client_id, message } in received {
        let player = client_id
            .entity()
            .filter(|&entity| world.get::<Player>(entity).is_some());
        let owner = player.and_then(|entity| world.get::<Player>(entity).map(|p| p.id));
        let result = match RoomContext::from_world(world) {
            Some(ctx) => plan(&ctx, &message),
            None => Err(RoomRejection::Refused("The site is not ready".into())),
        };
        let plan = match result {
            Ok(plan) => plan,
            Err(reason) => {
                debug!("rejected {message:?}: {reason}");
                send_rejection(world, client_id, reason.to_string());
                continue;
            }
        };
        let mut request = RoomRequest {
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
        let Some(room) = apply_plan(world, &request.plan, owner) else {
            continue;
        };
        let entity = world.resource::<Rooms>().entity(room);
        debug!("applied {:?} to room {}", request.command, room.0);
        world.trigger(RoomApplied {
            client: client_id,
            player,
            owner,
            command: request.command,
            cost: request.plan.cost,
            plan: request.plan,
            room,
            entity,
        });
    }
}

fn send_rejection(world: &mut World, client: ClientId, reason: String) {
    world.write_message(ToClients {
        targets: SendTargets::Single(client),
        message: CommandRejected { reason },
    });
}

/// Applies a validated plan. Returns the room acted on or created. Server
/// only; for tools and demo scripts that skip the command path.
pub fn apply_plan(world: &mut World, plan: &RoomPlan, owner: Option<PlayerId>) -> Option<RoomId> {
    match plan.action {
        RoomAction::Create => {
            let first = *plan.add.first()?;
            let id = world.resource_mut::<Rooms>().allocate_id();
            let mut record = RoomRecord {
                id,
                entity: Entity::PLACEHOLDER,
                kind: plan.kind.clone(),
                name: plan.name.clone(),
                owner,
                level: first.level,
                tiles: plan.add.iter().copied().collect(),
                bounds: TileRect::single(first),
                objects: Vec::new(),
                by_tag: Default::default(),
                entrances: Vec::new(),
                status: RoomStatus::default(),
                stats: RoomStats::default(),
                inputs: RoomInputs::default(),
                serves: Vec::new(),
                reachable: true,
                kitchen: None,
                revision: 0,
            };
            record.recompute_bounds();
            record.entity = world
                .spawn((
                    Replicated,
                    record.room(),
                    record.shape(),
                    RoomStatus::default(),
                    RoomEntrances::default(),
                    RoomStats::default(),
                ))
                .id();
            let mut map = world.resource_mut::<RoomMap>();
            for &tile in &plan.add {
                map.set(tile, id);
            }
            world.resource_mut::<Rooms>().insert(record);
            world.resource_mut::<FreshRooms>().0.insert(id);
            world.write_message(RoomChanged {
                room: id,
                change: RoomChange::Created,
            });
            Some(id)
        }
        RoomAction::Extend => {
            let id = plan.room?;
            let mut map = world.resource_mut::<RoomMap>();
            for &tile in &plan.add {
                map.set(tile, id);
            }
            let mut rooms = world.resource_mut::<Rooms>();
            let record = rooms.get_mut(id)?;
            record.tiles.extend(plan.add.iter().copied());
            record.recompute_bounds();
            rooms.mark_dirty(id);
            Some(id)
        }
        RoomAction::Shrink => {
            let id = plan.room?;
            world.resource_scope(|world, mut map: Mut<RoomMap>| {
                let mut rooms = world.resource_mut::<Rooms>();
                shape::take_tiles(&mut map, &mut rooms, id, &plan.remove);
            });
            Some(id)
        }
        RoomAction::Retype => {
            let id = plan.room?;
            let mut rooms = world.resource_mut::<Rooms>();
            rooms.get_mut(id)?.kind = plan.kind.clone();
            rooms.mark_dirty(id);
            Some(id)
        }
        RoomAction::Rename => {
            let id = plan.room?;
            let mut rooms = world.resource_mut::<Rooms>();
            rooms.get_mut(id)?.name = plan.name.clone();
            rooms.mark_dirty(id);
            Some(id)
        }
        RoomAction::Delete => {
            let id = plan.room?;
            delete_room(world, id);
            Some(id)
        }
    }
}

/// Deletes a room: frees its tiles, despawns its entity, announces it.
pub(crate) fn delete_room(world: &mut World, id: RoomId) {
    let record = world.resource_scope(|world, mut map: Mut<RoomMap>| {
        shape::forget_room(&mut map, &mut world.resource_mut::<Rooms>(), id)
    });
    if let Some(record) = record {
        world.despawn(record.entity());
        world.write_message(RoomChanged {
            room: id,
            change: RoomChange::Deleted,
        });
    }
}
