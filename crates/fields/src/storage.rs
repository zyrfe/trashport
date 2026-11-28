//! Sparse chunked storage of every field.

use std::fmt;

use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use protocol::coords::{CHUNK_AREA, CHUNK_SIZE, ChunkKey, TilePos, TileRect};
use protocol::fields::FieldKind;

/// The values of one field over one 32x32 chunk, indexed by
/// [`TilePos::local_index`]. Keeps its non-zero count and sum up to date.
#[derive(Clone, PartialEq, Eq)]
pub struct FieldChunk {
    values: Box<[u8; CHUNK_AREA]>,
    nonzero: u16,
    sum: u32,
}

impl Default for FieldChunk {
    fn default() -> Self {
        Self {
            values: Box::new([0; CHUNK_AREA]),
            nonzero: 0,
            sum: 0,
        }
    }
}

impl fmt::Debug for FieldChunk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FieldChunk")
            .field("nonzero", &self.nonzero)
            .field("sum", &self.sum)
            .finish()
    }
}

impl FieldChunk {
    /// A chunk holding `values`.
    pub fn from_values(values: Box<[u8; CHUNK_AREA]>) -> Self {
        let nonzero = values.iter().filter(|&&v| v != 0).count() as u16;
        let sum = values.iter().map(|&v| v as u32).sum();
        Self {
            values,
            nonzero,
            sum,
        }
    }

    pub fn get(&self, index: usize) -> u8 {
        self.values[index]
    }

    /// Sets one value and returns the old one.
    pub(crate) fn replace(&mut self, index: usize, value: u8) -> u8 {
        let old = std::mem::replace(&mut self.values[index], value);
        self.sum = self.sum - old as u32 + value as u32;
        match (old == 0, value == 0) {
            (true, false) => self.nonzero += 1,
            (false, true) => self.nonzero -= 1,
            _ => {}
        }
        old
    }

    /// Every value, indexed by [`TilePos::local_index`].
    pub fn values(&self) -> &[u8; CHUNK_AREA] {
        &self.values
    }

    /// Number of tiles with a non-zero value.
    pub fn nonzero(&self) -> usize {
        self.nonzero as usize
    }

    pub fn sum(&self) -> u32 {
        self.sum
    }

    pub fn max(&self) -> u8 {
        if self.nonzero == 0 {
            return 0;
        }
        self.values.iter().copied().max().unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.nonzero == 0
    }

    /// `(local index, value)` of every non-zero tile, in index order.
    pub fn iter_nonzero(&self) -> impl Iterator<Item = (usize, u8)> + '_ {
        self.values
            .iter()
            .enumerate()
            .filter(|&(_, &v)| v != 0)
            .map(|(i, &v)| (i, v))
            // Stop as soon as every non-zero value has been seen.
            .take(self.nonzero as usize)
    }
}

/// Every tile field, as sparse 32x32 chunks per [`FieldKind`].
///
/// The same resource exists on the server, where it is authoritative, and on
/// every client, where replication keeps it as a mirror (see the crate
/// docs). Read it the same way on both. Change it only on the server: a
/// client's changes are overwritten by the next update from the server.
///
/// A chunk with nothing in it is not stored, so an untouched map costs
/// nothing. Tiles outside the site read as 0 like any other.
///
/// # Noticing changes
///
/// Every change moves [`Fields::generation`] on and stamps its chunk with
/// it. A system that summarises an area at a low rate, such as a room's
/// cleanliness, remembers the generation it last looked at and asks
/// [`Fields::changed_since`] whether to look again. This works the same on
/// the server, inside one tick, and on a client.
#[derive(Resource, Default, Debug)]
pub struct Fields {
    layers: [HashMap<ChunkKey, FieldChunk>; FieldKind::COUNT],
    /// Changed since the last `FieldChunkChanged` was raised.
    touched: HashSet<(FieldKind, ChunkKey)>,
    /// Changed since clients were last sent an update.
    unsent: HashSet<(FieldKind, ChunkKey)>,
    /// Moves on with every change.
    generation: u64,
    /// The generation of each chunk's last change. Kept when a chunk empties.
    changed_at: HashMap<(FieldKind, ChunkKey), u64>,
}

impl Fields {
    fn layer(&self, kind: FieldKind) -> &HashMap<ChunkKey, FieldChunk> {
        &self.layers[kind.index()]
    }

    pub fn get(&self, kind: FieldKind, tile: TilePos) -> u8 {
        self.layer(kind)
            .get(&tile.chunk())
            .map_or(0, |chunk| chunk.get(tile.local_index()))
    }

    pub fn set(&mut self, kind: FieldKind, tile: TilePos, value: u8) {
        self.replace(kind, tile, value);
    }

    /// Sets a value and returns the old one.
    pub fn replace(&mut self, kind: FieldKind, tile: TilePos, value: u8) -> u8 {
        let key = tile.chunk();
        let layer = &mut self.layers[kind.index()];
        let chunk = match layer.get_mut(&key) {
            Some(chunk) => chunk,
            None if value == 0 => return 0,
            None => layer.entry(key).or_default(),
        };
        let old = chunk.replace(tile.local_index(), value);
        if old != value {
            if chunk.is_empty() {
                layer.remove(&key);
            }
            self.touched.insert((kind, key));
            self.unsent.insert((kind, key));
            self.stamp(kind, key);
        }
        old
    }

    fn stamp(&mut self, kind: FieldKind, key: ChunkKey) {
        self.generation += 1;
        self.changed_at.insert((kind, key), self.generation);
    }

    /// A counter that moves on with every change to any field. Starts at 0.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The [`Fields::generation`] of the last change to a value in this
    /// chunk, or 0 if none ever changed.
    pub fn changed_at(&self, kind: FieldKind, key: ChunkKey) -> u64 {
        self.changed_at.get(&(kind, key)).copied().unwrap_or(0)
    }

    /// Whether any value of `kind` in a chunk overlapping `rect` changed
    /// after generation `since`.
    pub fn changed_since(&self, kind: FieldKind, rect: TileRect, since: u64) -> bool {
        if self.generation <= since {
            return false;
        }
        chunks_overlapping(rect).any(|key| self.changed_at(kind, key) > since)
    }

    /// Adds `delta`, saturating at 0 and 255. Returns the new value.
    pub fn add(&mut self, kind: FieldKind, tile: TilePos, delta: i16) -> u8 {
        let old = self.get(kind, tile);
        let new = (old as i32 + delta as i32).clamp(0, u8::MAX as i32) as u8;
        if new != old {
            self.replace(kind, tile, new);
        }
        new
    }

    /// Sets a tile to 0. Returns the old value.
    pub fn clear(&mut self, kind: FieldKind, tile: TilePos) -> u8 {
        self.replace(kind, tile, 0)
    }

    /// Sum of the values in `rect`.
    pub fn sum_in(&self, kind: FieldKind, rect: TileRect) -> u32 {
        let mut sum = 0;
        for (key, chunk) in self.chunks_in(kind, rect) {
            let part = clip_to_chunk(rect, key);
            if part.area() == CHUNK_AREA {
                sum += chunk.sum();
            } else {
                sum += part
                    .tiles()
                    .map(|tile| chunk.get(tile.local_index()) as u32)
                    .sum::<u32>();
            }
        }
        sum
    }

    /// Largest value in `rect`.
    pub fn max_in(&self, kind: FieldKind, rect: TileRect) -> u8 {
        let mut max = 0;
        for (key, chunk) in self.chunks_in(kind, rect) {
            let part = clip_to_chunk(rect, key);
            let local = if part.area() == CHUNK_AREA {
                chunk.max()
            } else {
                part.tiles()
                    .map(|tile| chunk.get(tile.local_index()))
                    .max()
                    .unwrap_or(0)
            };
            max = max.max(local);
        }
        max
    }

    /// Number of non-zero tiles in `rect`.
    pub fn count_in(&self, kind: FieldKind, rect: TileRect) -> u32 {
        self.nonzero_in(kind, rect).count() as u32
    }

    /// `(tile, value)` of every non-zero tile in `rect`, chunk by chunk.
    /// Only stored chunks are visited.
    pub fn nonzero_in(
        &self,
        kind: FieldKind,
        rect: TileRect,
    ) -> impl Iterator<Item = (TilePos, u8)> + '_ {
        self.chunks_in(kind, rect).flat_map(move |(key, chunk)| {
            clip_to_chunk(rect, key).tiles().filter_map(move |tile| {
                let value = chunk.get(tile.local_index());
                (value != 0).then_some((tile, value))
            })
        })
    }

    /// `(tile, value)` of every non-zero tile of one chunk.
    pub fn nonzero_in_chunk(
        &self,
        kind: FieldKind,
        key: ChunkKey,
    ) -> impl Iterator<Item = (TilePos, u8)> + '_ {
        self.layer(kind)
            .get(&key)
            .into_iter()
            .flat_map(move |chunk| {
                chunk
                    .iter_nonzero()
                    .map(move |(index, value)| (key.tile(index), value))
            })
    }

    /// `(tile, value)` of every non-zero tile of a field, over the whole map,
    /// in a fixed order: chunks by key, tiles by index.
    pub fn nonzero(&self, kind: FieldKind) -> impl Iterator<Item = (TilePos, u8)> + '_ {
        self.chunk_keys(kind)
            .into_iter()
            .flat_map(move |key| self.nonzero_in_chunk(kind, key))
    }

    /// Changes every non-zero tile of a field to `f(tile, value)`, in the
    /// order of [`Fields::nonzero`]. For sweeps such as decay. Tiles that are
    /// 0 are not visited.
    pub fn map_nonzero(&mut self, kind: FieldKind, mut f: impl FnMut(TilePos, u8) -> u8) {
        for key in self.chunk_keys(kind) {
            let changes: Vec<(TilePos, u8)> = self
                .nonzero_in_chunk(kind, key)
                .filter_map(|(tile, value)| {
                    let new = f(tile, value);
                    (new != value).then_some((tile, new))
                })
                .collect();
            for (tile, value) in changes {
                self.set(kind, tile, value);
            }
        }
    }

    /// Sets every tile of `rect` to 0.
    pub fn clear_rect(&mut self, kind: FieldKind, rect: TileRect) {
        let tiles: Vec<TilePos> = self.nonzero_in(kind, rect).map(|(t, _)| t).collect();
        for tile in tiles {
            self.clear(kind, tile);
        }
    }

    pub fn chunk(&self, kind: FieldKind, key: ChunkKey) -> Option<&FieldChunk> {
        self.layer(kind).get(&key)
    }

    /// Puts a whole chunk in place, as a change: for loading a save.
    pub(crate) fn load_chunk(&mut self, kind: FieldKind, key: ChunkKey, chunk: FieldChunk) {
        if chunk.is_empty() {
            return;
        }
        self.layers[kind.index()].insert(key, chunk);
        self.touched.insert((kind, key));
        self.unsent.insert((kind, key));
        self.stamp(kind, key);
    }

    /// The stored chunks of a field, in no particular order.
    pub fn chunks(&self, kind: FieldKind) -> impl Iterator<Item = (ChunkKey, &FieldChunk)> {
        self.layer(kind).iter().map(|(key, chunk)| (*key, chunk))
    }

    /// Keys of the stored chunks of a field, sorted.
    pub fn chunk_keys(&self, kind: FieldKind) -> Vec<ChunkKey> {
        let mut keys: Vec<ChunkKey> = self.layer(kind).keys().copied().collect();
        keys.sort();
        keys
    }

    /// The stored chunks overlapping `rect`.
    pub fn chunks_in(
        &self,
        kind: FieldKind,
        rect: TileRect,
    ) -> impl Iterator<Item = (ChunkKey, &FieldChunk)> + '_ {
        let layer = self.layer(kind);
        chunks_overlapping(rect).filter_map(move |key| layer.get(&key).map(|chunk| (key, chunk)))
    }

    /// Number of non-zero tiles of a field.
    pub fn count(&self, kind: FieldKind) -> usize {
        self.layer(kind).values().map(FieldChunk::nonzero).sum()
    }

    /// Sum of a field over the whole map.
    pub fn total(&self, kind: FieldKind) -> u64 {
        self.layer(kind).values().map(|c| c.sum() as u64).sum()
    }

    /// Number of chunks stored for a field.
    pub fn chunk_count(&self, kind: FieldKind) -> usize {
        self.layer(kind).len()
    }

    /// Replaces a whole chunk without recording a change for replication.
    /// Clients use this to apply replicated chunks. An empty chunk is
    /// dropped. It still moves [`Fields::generation`] on.
    pub fn insert_chunk(&mut self, kind: FieldKind, key: ChunkKey, chunk: FieldChunk) {
        let layer = &mut self.layers[kind.index()];
        if chunk.is_empty() {
            layer.remove(&key);
        } else {
            layer.insert(key, chunk);
        }
        self.stamp(kind, key);
    }

    /// Drops a whole chunk without recording a change. It still moves
    /// [`Fields::generation`] on.
    pub fn remove_chunk(&mut self, kind: FieldKind, key: ChunkKey) {
        self.layers[kind.index()].remove(&key);
        self.stamp(kind, key);
    }

    /// Whether any chunk changed since clients were last sent an update.
    pub fn has_unsent(&self) -> bool {
        !self.unsent.is_empty()
    }

    /// Takes the chunks changed since the last call, for replication.
    pub(crate) fn take_unsent(&mut self) -> Vec<(FieldKind, ChunkKey)> {
        let mut unsent: Vec<_> = self.unsent.drain().collect();
        unsent.sort();
        unsent
    }

    /// Takes the chunks changed since the last call, for change messages.
    pub(crate) fn take_touched(&mut self) -> Vec<(FieldKind, ChunkKey)> {
        let mut touched: Vec<_> = self.touched.drain().collect();
        touched.sort();
        touched
    }
}

/// The chunks a rectangle overlaps, whether stored or not.
pub fn chunks_overlapping(rect: TileRect) -> impl Iterator<Item = ChunkKey> {
    let min = TilePos::new(rect.min_x, rect.min_z, rect.level).chunk();
    let max = TilePos::new(rect.max_x, rect.max_z, rect.level).chunk();
    let level = rect.level;
    let empty = rect.min_x > rect.max_x || rect.min_z > rect.max_z;
    (min.cz..=max.cz)
        .flat_map(move |cz| (min.cx..=max.cx).map(move |cx| ChunkKey::new(cx, cz, level)))
        .filter(move |_| !empty)
}

/// The part of `rect` inside chunk `key`.
fn clip_to_chunk(rect: TileRect, key: ChunkKey) -> TileRect {
    let origin = key.origin();
    TileRect {
        level: rect.level,
        min_x: rect.min_x.max(origin.x),
        min_z: rect.min_z.max(origin.z),
        max_x: rect.max_x.min(origin.x + CHUNK_SIZE - 1),
        max_z: rect.max_z.min(origin.z + CHUNK_SIZE - 1),
    }
}
