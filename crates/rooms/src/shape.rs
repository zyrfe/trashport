//! Tile-set helpers: connectivity, and taking tiles out of rooms.

use std::collections::{BTreeSet, VecDeque};

use protocol::coords::TilePos;
use protocol::rooms::{RoomId, Side};

use crate::map::RoomMap;
use crate::registry::{RoomRecord, Rooms};

/// Whether every tile is reachable from every other through edge
/// neighbours. An empty set counts as connected.
pub fn is_connected(tiles: &BTreeSet<TilePos>) -> bool {
    let Some(&first) = tiles.first() else {
        return true;
    };
    flood(tiles, first).len() == tiles.len()
}

/// The tiles reachable from `start` within `tiles`.
fn flood(tiles: &BTreeSet<TilePos>, start: TilePos) -> BTreeSet<TilePos> {
    let mut seen = BTreeSet::from([start]);
    let mut queue = VecDeque::from([start]);
    while let Some(tile) = queue.pop_front() {
        for side in Side::ALL {
            let next = side.neighbour(tile);
            if tiles.contains(&next) && seen.insert(next) {
                queue.push_back(next);
            }
        }
    }
    seen
}

/// The connected parts of a tile set, largest first; ties go to the part
/// with the smallest tile.
pub fn parts(tiles: &BTreeSet<TilePos>) -> Vec<BTreeSet<TilePos>> {
    let mut left = tiles.clone();
    let mut parts = Vec::new();
    while let Some(&start) = left.first() {
        let part = flood(&left, start);
        for tile in &part {
            left.remove(tile);
        }
        parts.push(part);
    }
    parts.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.first().cmp(&b.first())));
    parts
}

/// Takes tiles out of a room and marks it for a recompute. Tiles not in it
/// are ignored. The caller deletes the room if nothing is left.
pub(crate) fn take_tiles(map: &mut RoomMap, rooms: &mut Rooms, id: RoomId, tiles: &[TilePos]) {
    let Some(record) = rooms.get_mut(id) else {
        return;
    };
    for tile in tiles {
        if record.tiles.remove(tile) {
            map.set(*tile, RoomId::NONE);
        }
    }
    record.recompute_bounds();
    rooms.mark_dirty(id);
}

/// If a room has come apart, keeps its largest part and lets the rest go.
/// Returns how many tiles were let go.
pub(crate) fn keep_largest_part(map: &mut RoomMap, rooms: &mut Rooms, id: RoomId) -> usize {
    let Some(record) = rooms.get(id) else {
        return 0;
    };
    if is_connected(&record.tiles) {
        return 0;
    }
    let loose: Vec<TilePos> = parts(&record.tiles)
        .into_iter()
        .skip(1)
        .flatten()
        .collect();
    take_tiles(map, rooms, id, &loose);
    loose.len()
}

/// Removes a room from the records and frees its tiles. Returns its record
/// so the caller can despawn its entity.
pub(crate) fn forget_room(map: &mut RoomMap, rooms: &mut Rooms, id: RoomId) -> Option<RoomRecord> {
    let record = rooms.remove(id)?;
    for &tile in &record.tiles {
        if map.get(tile) == id {
            map.set(tile, RoomId::NONE);
        }
    }
    Some(record)
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::coords::TileRect;

    fn set(rect: TileRect) -> BTreeSet<TilePos> {
        rect.tiles().collect()
    }

    #[test]
    fn connectivity_and_parts() {
        let a = TileRect::from_corners(TilePos::new(0, 0, 0), TilePos::new(3, 3, 0));
        let mut tiles = set(a);
        assert!(is_connected(&tiles));
        // Cut a column through the middle.
        for z in 0..4 {
            tiles.remove(&TilePos::new(1, z, 0));
        }
        assert!(!is_connected(&tiles));
        let parts = parts(&tiles);
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].len(), 8, "the wider part first");
        assert_eq!(parts[1].len(), 4);
        // Diagonal neighbours do not connect.
        let diagonal = BTreeSet::from([TilePos::new(0, 0, 0), TilePos::new(1, 1, 0)]);
        assert!(!is_connected(&diagonal));
        // Nor do tiles on different levels.
        let stacked = BTreeSet::from([TilePos::new(0, 0, 0), TilePos::new(0, 0, 1)]);
        assert!(!is_connected(&stacked));
        assert!(is_connected(&BTreeSet::new()));
    }
}
