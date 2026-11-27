//! Tiles kept clear of walkers for reasons outside the grid and the placed
//! objects, such as the hull of a docked ship.

use std::collections::HashMap;

use bevy::prelude::*;
use protocol::coords::TilePos;

use crate::map::NavChanges;

/// Tiles that cannot be walked, grouped by a key entity. A blocked tile
/// behaves exactly like a tile under a movement-blocking object: it is not
/// walkable, routes and regions go around it, and [`crate::NavGrid::revision`]
/// bumps when that changes walkability.
///
/// Server only, like the rest of the map. Changes are applied with the other
/// map changes in [`crate::NavSystems`], so a set made in `SimSet::Main` is on
/// the map by the end of the frame. A walker standing on a tile that becomes
/// blocked can still leave: plan from [`crate::NavGrid::nearest_walkable`].
///
/// A key whose entity has been despawned is cleared automatically.
#[derive(Resource, Default, Debug)]
pub struct NavBlockers {
    sets: HashMap<Entity, Vec<TilePos>>,
    /// How many keys block each tile.
    counts: HashMap<TilePos, u32>,
    /// Tiles whose blocked state may have changed since the map last saw it.
    dirty: Vec<TilePos>,
}

impl NavBlockers {
    /// Tiles that cannot be walked while this key is set. Replaces any
    /// earlier set for the key.
    pub fn set(&mut self, key: Entity, mut tiles: Vec<TilePos>) {
        tiles.sort_unstable();
        tiles.dedup();
        if self.sets.get(&key) == Some(&tiles) {
            return;
        }
        self.clear(key);
        if tiles.is_empty() {
            return;
        }
        for &tile in &tiles {
            let count = self.counts.entry(tile).or_insert(0);
            *count += 1;
            if *count == 1 {
                self.dirty.push(tile);
            }
        }
        self.sets.insert(key, tiles);
    }

    pub fn clear(&mut self, key: Entity) {
        let Some(tiles) = self.sets.remove(&key) else {
            return;
        };
        for tile in tiles {
            if let Some(count) = self.counts.get_mut(&tile) {
                *count -= 1;
                if *count == 0 {
                    self.counts.remove(&tile);
                    self.dirty.push(tile);
                }
            }
        }
    }

    /// Whether any key blocks `tile`.
    pub fn is_blocked(&self, tile: TilePos) -> bool {
        self.counts.contains_key(&tile)
    }

    /// The tiles set for `key`, sorted.
    pub fn get(&self, key: Entity) -> Option<&[TilePos]> {
        self.sets.get(&key).map(Vec::as_slice)
    }

    /// The keys that are set.
    pub fn keys(&self) -> impl Iterator<Item = Entity> + '_ {
        self.sets.keys().copied()
    }

    /// Number of keys set.
    pub fn len(&self) -> usize {
        self.sets.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sets.is_empty()
    }

    /// Whether changes are waiting for the map.
    pub fn has_changes(&self) -> bool {
        !self.dirty.is_empty()
    }

    /// Moves the changes since the last call into `changes`, for
    /// [`crate::NavGrid::update`]. The plugin does this every update; tests
    /// and tools that keep a map by hand call it themselves.
    pub fn take_changes(&mut self, changes: &mut NavChanges) {
        let mut dirty = std::mem::take(&mut self.dirty);
        dirty.sort_unstable();
        dirty.dedup();
        for tile in dirty {
            changes.blocked(tile, self.is_blocked(tile));
        }
    }
}
