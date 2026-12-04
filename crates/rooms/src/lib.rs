//! Rooms and bays: designated areas of floor with a type (shop, diner,
//! restroom and so on), what each type requires, and whether a room is
//! working.
//!
//! Headless. Shared types are in `protocol::rooms`; this crate registers
//! them and owns the rules.
//!
//! # Rooms
//!
//! A room is a connected set of floored tiles on one level, with a type from
//! `assets/data/rooms.ron`, a name, an owner and a [`RoomId`]. Each tile is
//! in at most one room. A room is not defined by walls: bays are often
//! open-fronted, and only types marked `enclosed` need walls.
//!
//! - Per tile: [`RoomMap`], chunked like the grid and replicated the same
//!   way (see [`map`]). Tiles are never entities.
//! - Per room: one replicated entity with `Room`, `RoomShape`, `RoomStatus`,
//!   `RoomEntrances` and `RoomStats`, found by id with [`RoomIndex`] on
//!   server and client.
//! - Server only: [`Rooms`], every room's tiles, objects, entrances, status
//!   and statistics, and the queries other crates call.
//!
//! # Commands
//!
//! Clients send [`RoomCommand`]s: designate, extend, shrink, retype,
//! rename, delete. See [`commands`] for validation and the [`RoomRequest`]
//! and [`RoomApplied`] hooks. [`protocol::rooms::bay_walls`] gives the
//! client the wall commands to block out a bay quickly.
//!
//! # Whether a room works
//!
//! Each room's status is worked out when something it depends on changes,
//! never by sweeping every room: see [`status`] for the rules and [`follow`]
//! for what marks a room. [`RoomChanged`] announces each change.
//!
//! # Order in a frame (server)
//!
//! Build commands are applied in `Update`. Then, in `PostUpdate`, after the
//! grid flushes its changes, after the walkability map has followed them
//! ([`nav::NavSystems`]) and before replicon sends, [`RoomsSystems`] run in
//! order: room commands, following the grid, the map's regions and inputs,
//! status, flushing the room map. Systems in `FixedUpdate` see the result of
//! the frame before.

pub mod commands;
pub mod follow;
pub mod map;
pub mod registry;
mod save;
pub mod shape;
pub mod status;

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use net::{is_client, is_server};
use protocol::defs::GameData;
use protocol::rooms::{
    Room, RoomChanged, RoomCommand, RoomEntrances, RoomShape, RoomStats, RoomStatus,
    SetRoomQuality, SetRoomStaff,
};

pub use commands::{
    MAX_RECT_AREA, MAX_ROOM_TILES, RoomAction, RoomApplied, RoomContext, RoomPlan,
    RoomRejection, RoomRequest, apply_plan, check_tile, floored, plan,
};
pub use map::{RoomChunk, RoomChunkChanged, RoomChunkKey, RoomChunkTiles, RoomMap};
pub use protocol::rooms::RoomId;
pub use registry::{Nearest, RoomIndex, RoomInputs, RoomLookup, RoomRecord, Rooms};
pub use status::{EvalContext, Evaluation, NoOtherRooms, OtherRooms, evaluate, evaluate_with, open_neighbours};

pub struct RoomsPlugin;

/// The rooms crate's server passes in `PostUpdate`, in this order, after
/// `grid::flush_changes` and `nav::NavSystems`, and before replicon sends.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RoomsSystems {
    /// Room commands from clients.
    Commands,
    /// Floor, walls and inputs from other crates.
    Follow,
    /// Status recomputes of dirty rooms, and [`RoomChanged`].
    Status,
    /// The room map's replication.
    Flush,
}

impl Plugin for RoomsPlugin {
    fn build(&self, app: &mut App) {
        if let Some(data) = app.world().get_resource::<GameData>()
            && let Err(err) = validate(data)
        {
            panic!("assets/data/rooms.ron: {err}");
        }
        ::save::SaveAppExt::add_save_section::<save::RoomsSection>(app);
        app.init_resource::<RoomMap>()
            .init_resource::<RoomIndex>()
            .init_resource::<Rooms>()
            .init_resource::<status::FreshRooms>()
            .init_resource::<follow::GridShadow>()
            .init_resource::<map::RoomChunkEntities>()
            .init_resource::<map::MirrorEntities>()
            .add_message::<RoomChunkChanged>()
            .add_message::<RoomChanged>()
            .add_message::<SetRoomStaff>()
            .add_message::<SetRoomQuality>()
            .replicate::<Room>()
            .replicate::<RoomShape>()
            .replicate::<RoomStatus>()
            .replicate::<RoomEntrances>()
            .replicate::<RoomStats>()
            .replicate::<RoomChunkKey>()
            .replicate_diff::<RoomChunkTiles>()
            .add_client_message::<RoomCommand>(Channel::Ordered)
            .add_observer(registry::index_room)
            .add_observer(registry::unindex_room)
            .add_observer(map::forget_removed_chunk)
            .add_observer(follow::guard_floor_removal)
            .add_observer(follow::planned_floor_gone)
            .add_observer(follow::object_placed)
            .add_observer(follow::object_removed)
            .add_observer(follow::object_broke)
            .add_observer(follow::object_fixed)
            .configure_sets(
                PostUpdate,
                (
                    RoomsSystems::Commands,
                    RoomsSystems::Follow,
                    RoomsSystems::Status,
                    RoomsSystems::Flush,
                )
                    .chain()
                    .after(grid::flush_changes)
                    .after(nav::NavSystems)
                    .before(ServerSystems::Send)
                    .run_if(is_server),
            )
            .add_systems(
                PostUpdate,
                (
                    commands::process_room_commands.in_set(RoomsSystems::Commands),
                    (
                        follow::follow_grid,
                        follow::follow_regions,
                        follow::read_inputs,
                    )
                        .chain()
                        .in_set(RoomsSystems::Follow),
                    status::recompute_dirty.in_set(RoomsSystems::Status),
                    map::flush_map.in_set(RoomsSystems::Flush),
                ),
            )
            .add_systems(
                PreUpdate,
                map::receive_chunks
                    .after(ClientSystems::Receive)
                    .run_if(is_client),
            );
    }
}

/// Checks the room types in `rooms.ron` against each other, the objects and
/// the staff roles.
pub fn validate(data: &GameData) -> Result<(), String> {
    let mut ids = std::collections::BTreeSet::new();
    for def in &data.rooms {
        if !ids.insert(def.id.as_str()) {
            return Err(format!("duplicate room type id `{}`", def.id));
        }
        if def.min_tiles == 0 || def.min_width == 0 {
            return Err(format!("room type `{}` needs a size of at least 1", def.id));
        }
        if def.enclosure == protocol::rooms::Enclosure::Enclosed && def.max_entrance_width == 0 {
            return Err(format!("room type `{}` can never have a doorway", def.id));
        }
        if def.cost_per_tile < 0 {
            return Err(format!("room type `{}` has a negative cost", def.id));
        }
        if !def.mess_multiplier.is_finite() || def.mess_multiplier < 0.0 {
            return Err(format!(
                "room type `{}` needs a mess_multiplier of 0 or more",
                def.id
            ));
        }
        if let Some(staff) = &def.staff {
            match staff.staff_role() {
                None => {
                    return Err(format!(
                        "room type `{}` needs staff `{}`, which is no staff role",
                        def.id, staff.role
                    ));
                }
                Some(role) if !role.works_in_rooms() => {
                    return Err(format!(
                        "room type `{}` needs staff `{}`, who do not work in rooms",
                        def.id, staff.role
                    ));
                }
                Some(_) if staff.count == 0 => {
                    return Err(format!(
                        "room type `{}` needs no `{}`; leave the staff out",
                        def.id, staff.role
                    ));
                }
                Some(_) => {}
            }
        }
        for need in &def.required {
            if need.count == 0 {
                return Err(format!(
                    "room type `{}` requires no `{}`; leave it out",
                    def.id, need.tag
                ));
            }
            if !data.objects.iter().any(|object| object.has_tag(&need.tag)) {
                return Err(format!(
                    "room type `{}` requires `{}`, which no object is tagged",
                    def.id, need.tag
                ));
            }
        }
        for rule in &def.capacity {
            if !def.serves(rule.need) {
                return Err(format!(
                    "room type `{}` counts capacity for {:?}, which it does not serve",
                    def.id, rule.need
                ));
            }
        }
        for kind in &def.kitchen_for {
            match data.room_type(kind) {
                None => {
                    return Err(format!(
                        "room type `{}` is a kitchen for `{kind}`, which is no room type",
                        def.id
                    ));
                }
                Some(fed) if fed.is_kitchen() => {
                    return Err(format!(
                        "room type `{}` is a kitchen for `{kind}`, which is a kitchen itself",
                        def.id
                    ));
                }
                Some(_) => {}
            }
        }
        let fed = data.rooms.iter().any(|t| t.is_kitchen_for(&def.id));
        if let Some(need) = def.required.iter().find(|need| need.from_kitchen)
            && !fed
        {
            return Err(format!(
                "room type `{}` takes `{}` from a kitchen, but no room type is a kitchen for it",
                def.id, need.tag
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
