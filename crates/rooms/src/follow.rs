//! Rooms follow the world: floor, walls and objects changing under and
//! around them, and what other crates report about them.
//!
//! - **Floor and walls.** The grid only says which chunk changed, so the
//!   server keeps a copy of every chunk it has seen and compares on each
//!   [`ChunkChanged`] to find the exact tiles and edges. Floor gone from a
//!   room tile takes the tile out of the room; a room left with no tiles is
//!   deleted. Floor or a wall changing on or beside a room marks it dirty.
//! - **Bulldozing.** A build command that would take floor out of the
//!   middle of a room and leave it in pieces is refused through
//!   [`BuildRequest`], with the same rule as shrinking a room by command.
//!   One that takes all of a room's floor deletes the room. Calling off a
//!   planned floor a room was designated on counts as taking floor out:
//!   the tile leaves the room when its blueprint goes unbuilt.
//! - **Objects.** Placing or removing an object marks the rooms on and
//!   beside its footprint dirty; an object breaking or being fixed marks the
//!   room it counts for.
//! - **Reach.** When what can reach what changes anywhere
//!   ([`nav::NavGrid::regions_revision`]), every room's entrances are asked
//!   again whether they can be reached from outdoors, a constant-time look
//!   per entrance, and only the rooms whose answer changed are marked. A
//!   wall that seals off the corridor to a room far away is followed so.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use bevy::prelude::*;
use build::{BuildChange, BuildRequest, Blueprints};
use grid::{Chunk, ChunkChanged, Grid, Layer};
use nav::NavGrid;
use net::Role;
use protocol::build::{Blueprint, BlueprintWork, PlacedObject, footprint_rect};
use protocol::coords::{CHUNK_AREA, ChunkKey, Edge, EdgeAxis, TilePos};
use protocol::rooms::{RoomChange, RoomChanged, RoomId, SetRoomQuality, SetRoomStaff, Side};
use protocol::wear::OutOfOrder;

use crate::map::RoomMap;
use crate::registry::Rooms;
use crate::shape;

/// Server: the grid as the rooms last saw it, per chunk.
#[derive(Resource, Default, Debug)]
pub(crate) struct GridShadow(HashMap<ChunkKey, Chunk>);

/// What changed in one chunk since it was last seen.
#[derive(Default)]
struct GridDiff {
    /// Tiles whose floor changed, and whether they have floor now.
    floors: Vec<(TilePos, bool)>,
    walls: Vec<Edge>,
}

fn diff_chunk(key: ChunkKey, before: Option<&Chunk>, now: Option<&Chunk>, out: &mut GridDiff) {
    const EMPTY: [u8; CHUNK_AREA] = [0; CHUNK_AREA];
    fn layer(chunk: Option<&Chunk>, layer: Layer) -> &[u8] {
        chunk.map_or(&EMPTY[..], |chunk| chunk.layer(layer))
    }
    for kind in Layer::ALL {
        let (was, is) = (layer(before, kind), layer(now, kind));
        if was == is {
            continue;
        }
        for (index, (a, b)) in was.iter().zip(is.iter()).enumerate() {
            if a == b {
                continue;
            }
            let tile = key.tile(index);
            match kind {
                Layer::Floor => out.floors.push((tile, *b != 0)),
                Layer::WallNorth => out
                    .walls
                    .push(Edge::new(tile.x, tile.z, tile.level, EdgeAxis::X)),
                Layer::WallWest => out
                    .walls
                    .push(Edge::new(tile.x, tile.z, tile.level, EdgeAxis::Z)),
            }
        }
    }
}

/// Marks the rooms of `tile` and its four neighbours dirty.
fn touch_around(map: &RoomMap, rooms: &mut Rooms, tile: TilePos) {
    if let Some(id) = map.at(tile) {
        rooms.mark_dirty(id);
    }
    for side in Side::ALL {
        if let Some(id) = map.at(side.neighbour(tile)) {
            rooms.mark_dirty(id);
        }
    }
}

/// Server: follows floor and wall changes. Runs after the grid flushes.
pub(crate) fn follow_grid(
    mut chunks: MessageReader<ChunkChanged>,
    grid: Res<Grid>,
    mut shadow: ResMut<GridShadow>,
    mut map: ResMut<RoomMap>,
    mut rooms: ResMut<Rooms>,
    mut commands: Commands,
    mut changed: MessageWriter<RoomChanged>,
) {
    let keys: BTreeSet<ChunkKey> = chunks.read().map(|c| c.0).collect();
    if keys.is_empty() {
        return;
    }
    let mut diff = GridDiff::default();
    for key in keys {
        let now = grid.chunk(key);
        diff_chunk(key, shadow.0.get(&key), now, &mut diff);
        match now {
            Some(chunk) => {
                shadow.0.insert(key, chunk.clone());
            }
            None => {
                shadow.0.remove(&key);
            }
        }
    }
    if map.count() == 0 {
        return;
    }
    let mut lost: BTreeMap<RoomId, Vec<TilePos>> = BTreeMap::new();
    for &(tile, floored) in &diff.floors {
        if !floored && let Some(id) = map.at(tile) {
            lost.entry(id).or_default().push(tile);
        }
        touch_around(&map, &mut rooms, tile);
    }
    for edge in &diff.walls {
        for tile in edge.tiles() {
            if let Some(id) = map.at(tile) {
                rooms.mark_dirty(id);
            }
        }
    }
    lose_tiles(lost, &mut map, &mut rooms, &mut commands, &mut changed);
}

/// Takes tiles that lost their floor out of their rooms, deleting rooms
/// left empty.
fn lose_tiles(
    lost: BTreeMap<RoomId, Vec<TilePos>>,
    map: &mut RoomMap,
    rooms: &mut Rooms,
    commands: &mut Commands,
    changed: &mut MessageWriter<RoomChanged>,
) {
    for (id, tiles) in lost {
        shape::take_tiles(map, rooms, id, &tiles);
        if rooms.get(id).is_some_and(|r| r.tile_count() == 0) {
            if let Some(record) = shape::forget_room(map, rooms, id) {
                commands.entity(record.entity()).despawn();
                changed.write(RoomChanged {
                    room: id,
                    change: RoomChange::Deleted,
                });
            }
            continue;
        }
        // Build commands cannot split a room (see `guard_floor_removal`),
        // but other changes to the grid can.
        let loose = shape::keep_largest_part(map, rooms, id);
        if loose > 0 {
            warn!("room {} came apart; kept its largest part, let {loose} tiles go", id.0);
        }
    }
}

/// Refuses a build command that would leave a room in pieces by taking
/// floor out of it, or calling off floor it was designated on.
pub(crate) fn guard_floor_removal(
    mut request: On<BuildRequest>,
    map: Res<RoomMap>,
    rooms: Res<Rooms>,
    plans: Res<Blueprints>,
) {
    let mut lost: BTreeMap<RoomId, BTreeSet<TilePos>> = BTreeMap::new();
    for change in &request.plan.changes {
        let tile = match change {
            BuildChange::Floor { tile, floor } if floor.is_none() => *tile,
            BuildChange::CancelBlueprint { entity, .. } => match plans.work(*entity) {
                Some(BlueprintWork::Floor { tile, floor }) if !floor.is_none() => *tile,
                _ => continue,
            },
            _ => continue,
        };
        if let Some(id) = map.at(tile) {
            lost.entry(id).or_default().insert(tile);
        }
    }
    for (id, tiles) in lost {
        let Some(record) = rooms.get(id) else {
            continue;
        };
        if tiles.len() >= record.tile_count() {
            continue;
        }
        let left: BTreeSet<TilePos> = record.tiles().filter(|t| !tiles.contains(t)).collect();
        if !shape::is_connected(&left) {
            request.event_mut().refuse(format!(
                "That would split {} in two. Shrink the room first",
                record.name()
            ));
            return;
        }
    }
}

/// Server: a planned floor called off before it was built takes its tile
/// out of the room designated on it. One that was built leaves real floor
/// behind and changes nothing here.
#[allow(clippy::too_many_arguments)]
pub(crate) fn planned_floor_gone(
    remove: On<Remove<Blueprint>>,
    role: Option<Res<Role>>,
    blueprints: Query<&Blueprint>,
    grid: Res<Grid>,
    mut map: ResMut<RoomMap>,
    mut rooms: ResMut<Rooms>,
    mut commands: Commands,
    mut changed: MessageWriter<RoomChanged>,
) {
    if !is_server(role) || map.count() == 0 {
        return;
    }
    let Ok(Blueprint {
        work: BlueprintWork::Floor { tile, floor },
        ..
    }) = blueprints.get(remove.entity)
    else {
        return;
    };
    if floor.is_none() || grid.has_floor(*tile) {
        return;
    }
    let Some(id) = map.at(*tile) else {
        return;
    };
    let lost = BTreeMap::from([(id, vec![*tile])]);
    lose_tiles(lost, &mut map, &mut rooms, &mut commands, &mut changed);
}

fn is_server(role: Option<Res<Role>>) -> bool {
    role.is_some_and(|role| *role == Role::Server)
}

/// Marks the rooms on and around an object's footprint dirty.
fn touch_footprint(object: &PlacedObject, map: &RoomMap, rooms: &mut Rooms) {
    let rect = footprint_rect(object.origin, object.size);
    for z in rect.min_z - 1..=rect.max_z + 1 {
        for x in rect.min_x - 1..=rect.max_x + 1 {
            if let Some(id) = map.at(TilePos::new(x, z, rect.level)) {
                rooms.mark_dirty(id);
            }
        }
    }
}

pub(crate) fn object_placed(
    insert: On<Insert<PlacedObject>>,
    role: Option<Res<Role>>,
    objects: Query<&PlacedObject>,
    map: Res<RoomMap>,
    mut rooms: ResMut<Rooms>,
) {
    if !is_server(role) || map.count() == 0 {
        return;
    }
    if let Ok(object) = objects.get(insert.entity) {
        touch_footprint(object, &map, &mut rooms);
    }
}

pub(crate) fn object_removed(
    remove: On<Discard<PlacedObject>>,
    role: Option<Res<Role>>,
    objects: Query<&PlacedObject>,
    map: Res<RoomMap>,
    mut rooms: ResMut<Rooms>,
) {
    if !is_server(role) || map.count() == 0 {
        return;
    }
    if let Ok(object) = objects.get(remove.entity) {
        touch_footprint(object, &map, &mut rooms);
    }
}

pub(crate) fn object_broke(
    add: On<Add<OutOfOrder>>,
    role: Option<Res<Role>>,
    mut rooms: ResMut<Rooms>,
) {
    if is_server(role)
        && let Some(id) = rooms.room_of_object(add.entity)
    {
        rooms.mark_dirty(id);
    }
}

pub(crate) fn object_fixed(
    remove: On<Remove<OutOfOrder>>,
    role: Option<Res<Role>>,
    mut rooms: ResMut<Rooms>,
) {
    if is_server(role)
        && let Some(id) = rooms.room_of_object(remove.entity)
    {
        rooms.mark_dirty(id);
    }
}

/// Server: re-checks whether rooms can be reached when the map's regions
/// change, and marks those whose answer changed.
pub(crate) fn follow_regions(
    nav: Option<Res<NavGrid>>,
    mut seen: Local<Option<u64>>,
    mut rooms: ResMut<Rooms>,
) {
    let Some(nav) = nav.filter(|nav| nav.is_ready()) else {
        return;
    };
    let revision = nav.regions_revision();
    if *seen == Some(revision) {
        return;
    }
    *seen = Some(revision);
    let flipped: Vec<RoomId> = rooms
        .iter()
        .filter(|record| {
            let now = record
                .entrances
                .iter()
                .any(|e| e.inside_tiles().any(|tile| nav.reaches_outdoors(tile)));
            now != record.reachable
        })
        .map(|record| record.id)
        .collect();
    for id in flipped {
        rooms.mark_dirty(id);
    }
}

/// Server: takes in staffing and quality reported by other crates.
pub(crate) fn read_inputs(
    mut staff: MessageReader<SetRoomStaff>,
    mut quality: MessageReader<SetRoomQuality>,
    mut rooms: ResMut<Rooms>,
) {
    for report in staff.read() {
        if let Some(record) = rooms.get_mut(report.room)
            && record.inputs.staff != report.staff
        {
            record.inputs.staff = report.staff;
            rooms.mark_dirty(report.room);
        }
    }
    for report in quality.read() {
        let Some(record) = rooms.get_mut(report.room) else {
            continue;
        };
        let slot = match report.source {
            protocol::rooms::QualitySource::Cleanliness => &mut record.inputs.cleanliness,
            protocol::rooms::QualitySource::Research => &mut record.inputs.research,
        };
        if *slot != report.points {
            *slot = report.points;
            rooms.mark_dirty(report.room);
        }
    }
}
