//! Which room each tile is in: chunked per-tile storage and its replication.
//!
//! [`RoomMap`] stores, per 32x32 chunk that has any room in it, one
//! [`RoomId`] per tile. Every app has one: the server's is authoritative, a
//! client's mirrors it. Server code changes it only through the rooms crate.
//!
//! Each stored chunk is also a replicated entity on the server, carrying
//! [`RoomChunkKey`] and [`RoomChunkTiles`]. Once a frame [`flush_map`] turns
//! the recorded changes into diffs of runs of tiles through replicon's diff
//! API; a client that has not seen a chunk, such as one that just joined,
//! gets it whole, encoded as runs, so a chunk of a few rectangular rooms is
//! a few dozen bytes. A chunk left with no room in it is despawned and the
//! client drops it. Both sides raise [`RoomChunkChanged`].

use std::collections::HashMap;

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use protocol::coords::{CHUNK_AREA, ChunkKey, TilePos};
use protocol::rooms::RoomId;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// One chunk of room ids.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomChunk {
    tiles: Box<[RoomId; CHUNK_AREA]>,
    used: u16,
}

impl Default for RoomChunk {
    fn default() -> Self {
        Self {
            tiles: Box::new([RoomId::NONE; CHUNK_AREA]),
            used: 0,
        }
    }
}

impl RoomChunk {
    pub fn from_tiles(tiles: Box<[RoomId; CHUNK_AREA]>) -> Self {
        let used = tiles.iter().filter(|id| !id.is_none()).count() as u16;
        Self { tiles, used }
    }

    /// Room ids indexed by [`TilePos::local_index`].
    pub fn tiles(&self) -> &[RoomId; CHUNK_AREA] {
        &self.tiles
    }

    /// Tiles in some room.
    pub fn used(&self) -> u16 {
        self.used
    }
}

/// The room of every tile. See the module docs.
#[derive(Resource, Default, Debug)]
pub struct RoomMap {
    chunks: HashMap<ChunkKey, RoomChunk>,
    /// Server: indices changed since the last flush, per chunk.
    pending: HashMap<ChunkKey, Vec<u16>>,
}

impl RoomMap {
    /// The room `tile` is in, or [`RoomId::NONE`].
    pub fn get(&self, tile: TilePos) -> RoomId {
        self.chunks
            .get(&tile.chunk())
            .map_or(RoomId::NONE, |chunk| chunk.tiles[tile.local_index()])
    }

    /// The room `tile` is in.
    pub fn at(&self, tile: TilePos) -> Option<RoomId> {
        self.get(tile).some()
    }

    /// Whether `tile` is in `room`.
    pub fn is_in(&self, tile: TilePos, room: RoomId) -> bool {
        !room.is_none() && self.get(tile) == room
    }

    /// Sets a tile's room and records the change. Returns the old one.
    pub(crate) fn set(&mut self, tile: TilePos, room: RoomId) -> RoomId {
        let key = tile.chunk();
        let index = tile.local_index();
        let chunk = match self.chunks.get_mut(&key) {
            Some(chunk) => chunk,
            None if room.is_none() => return RoomId::NONE,
            None => self.chunks.entry(key).or_default(),
        };
        let old = std::mem::replace(&mut chunk.tiles[index], room);
        if old == room {
            return old;
        }
        match (old.is_none(), room.is_none()) {
            (true, false) => chunk.used += 1,
            (false, true) => chunk.used -= 1,
            _ => {}
        }
        if chunk.used == 0 {
            self.chunks.remove(&key);
        }
        self.pending.entry(key).or_default().push(index as u16);
        old
    }

    pub fn chunk(&self, key: ChunkKey) -> Option<&RoomChunk> {
        self.chunks.get(&key)
    }

    pub fn chunks(&self) -> impl Iterator<Item = (ChunkKey, &RoomChunk)> {
        self.chunks.iter().map(|(key, chunk)| (*key, chunk))
    }

    /// Tiles in some room, on every level.
    pub fn count(&self) -> usize {
        self.chunks.values().map(|chunk| chunk.used as usize).sum()
    }

    /// Client: replaces a chunk without recording a change.
    pub fn insert_chunk(&mut self, key: ChunkKey, chunk: RoomChunk) {
        if chunk.used == 0 {
            self.chunks.remove(&key);
        } else {
            self.chunks.insert(key, chunk);
        }
    }

    /// Client: drops a chunk without recording a change.
    pub fn remove_chunk(&mut self, key: ChunkKey) {
        self.chunks.remove(&key);
    }

    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Takes the changed tile indices per chunk, sorted and without repeats.
    pub(crate) fn take_pending(&mut self) -> Vec<(ChunkKey, Vec<u16>)> {
        let mut out: Vec<(ChunkKey, Vec<u16>)> = std::mem::take(&mut self.pending)
            .into_iter()
            .map(|(key, mut indices)| {
                indices.sort_unstable();
                indices.dedup();
                (key, indices)
            })
            .collect();
        out.sort_by_key(|(key, _)| *key);
        out
    }
}

/// Raised where room tiles live when a chunk of them changes: on the server
/// in `PostUpdate` after the change, on a client in `PreUpdate` after it
/// arrives. For the client's floor tint.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RoomChunkChanged(pub ChunkKey);

/// Which chunk a replicated room-chunk entity carries.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[component(immutable)]
pub struct RoomChunkKey(pub ChunkKey);

/// The replicated copy of one chunk of a [`RoomMap`]. Changed on the server
/// only through replicon's diff API, by [`flush_map`].
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct RoomChunkTiles(pub Box<[RoomId; CHUNK_AREA]>);

/// A run of tiles in index order that all belong to `room`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TileRun {
    pub start: u16,
    pub len: u16,
    pub room: RoomId,
}

/// The tiles of one chunk that changed in one flush, as runs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomTileDiff(pub Vec<TileRun>);

impl Diffable for RoomChunkTiles {
    type Diff = RoomTileDiff;

    fn apply_diff(&mut self, diff: &Self::Diff) -> Result<()> {
        for run in &diff.0 {
            let start = run.start as usize;
            let end = start + run.len as usize;
            let slots = self
                .0
                .get_mut(start..end)
                .ok_or("room tile run out of range")?;
            slots.fill(run.room);
        }
        Ok(())
    }
}

/// Runs of equal ids covering a whole chunk: `(length, id)` pairs. Postcard
/// writes both as varints.
fn encode_runs(tiles: &[RoomId; CHUNK_AREA]) -> Vec<(u32, u32)> {
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for id in tiles.iter() {
        match runs.last_mut() {
            Some((len, last)) if *last == id.0 => *len += 1,
            _ => runs.push((1, id.0)),
        }
    }
    runs
}

fn decode_runs(runs: &[(u32, u32)]) -> Option<Box<[RoomId; CHUNK_AREA]>> {
    let mut tiles = Box::new([RoomId::NONE; CHUNK_AREA]);
    let mut at = 0usize;
    for &(len, id) in runs {
        let end = at.checked_add(len as usize)?;
        tiles.get_mut(at..end)?.fill(RoomId(id));
        at = end;
    }
    (at == CHUNK_AREA).then_some(tiles)
}

impl Serialize for RoomChunkTiles {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        encode_runs(&self.0).serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for RoomChunkTiles {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let runs = Vec::<(u32, u32)>::deserialize(deserializer)?;
        decode_runs(&runs)
            .map(RoomChunkTiles)
            .ok_or_else(|| serde::de::Error::custom("malformed room chunk"))
    }
}

/// The changed indices of a chunk, sorted, as runs of their new ids.
fn diff_runs(tiles: &[RoomId; CHUNK_AREA], indices: &[u16]) -> Vec<TileRun> {
    let mut runs: Vec<TileRun> = Vec::new();
    for &index in indices {
        let room = tiles[index as usize];
        match runs.last_mut() {
            Some(run) if run.start + run.len == index && run.room == room => run.len += 1,
            _ => runs.push(TileRun {
                start: index,
                len: 1,
                room,
            }),
        }
    }
    runs
}

/// Server: the replicated entity of each room chunk.
#[derive(Resource, Default, Debug)]
pub struct RoomChunkEntities(pub HashMap<ChunkKey, Entity>);

/// Client: which replicated entity each mirrored chunk came from.
#[derive(Resource, Default, Debug)]
pub(crate) struct MirrorEntities(HashMap<ChunkKey, Entity>);

/// Server: sends the chunks changed since the last frame.
pub fn flush_map(
    mut commands: Commands,
    mut map: ResMut<RoomMap>,
    mut entities: ResMut<RoomChunkEntities>,
    mut changed: MessageWriter<RoomChunkChanged>,
) {
    if !map.has_pending() {
        return;
    }
    for (key, indices) in map.take_pending() {
        changed.write(RoomChunkChanged(key));
        match (map.chunk(key), entities.0.get(&key).copied()) {
            (None, None) => {}
            (None, Some(entity)) => {
                commands.entity(entity).despawn();
                entities.0.remove(&key);
            }
            (Some(chunk), None) => {
                let entity = commands
                    .spawn((
                        Replicated,
                        RoomChunkKey(key),
                        RoomChunkTiles(chunk.tiles.clone()),
                    ))
                    .id();
                entities.0.insert(key, entity);
            }
            (Some(chunk), Some(entity)) => {
                let runs = diff_runs(&chunk.tiles, &indices);
                if !runs.is_empty() {
                    commands
                        .entity(entity)
                        .apply_diff::<RoomChunkTiles>(RoomTileDiff(runs));
                }
            }
        }
    }
}

/// Client: copies replicated chunks into the [`RoomMap`] mirror.
pub(crate) fn receive_chunks(
    chunks: Query<(Entity, &RoomChunkKey, &RoomChunkTiles), Changed<RoomChunkTiles>>,
    mut map: ResMut<RoomMap>,
    mut mirror: ResMut<MirrorEntities>,
    mut changed: MessageWriter<RoomChunkChanged>,
) {
    for (entity, key, tiles) in &chunks {
        map.insert_chunk(key.0, RoomChunk::from_tiles(tiles.0.clone()));
        mirror.0.insert(key.0, entity);
        changed.write(RoomChunkChanged(key.0));
    }
}

/// Client: a chunk the server dropped is dropped from the mirror too.
pub(crate) fn forget_removed_chunk(
    remove: On<Remove<RoomChunkTiles>>,
    role: Option<Res<net::Role>>,
    keys: Query<&RoomChunkKey>,
    mut map: ResMut<RoomMap>,
    mut mirror: ResMut<MirrorEntities>,
    mut changed: MessageWriter<RoomChunkChanged>,
) {
    if role.is_none_or(|role| *role != net::Role::Client) {
        return;
    }
    let Ok(key) = keys.get(remove.entity) else {
        return;
    };
    if mirror.0.get(&key.0) == Some(&remove.entity) {
        mirror.0.remove(&key.0);
        map.remove_chunk(key.0);
        changed.write(RoomChunkChanged(key.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_tracks_tiles_and_drops_empty_chunks() {
        let mut map = RoomMap::default();
        let a = TilePos::new(31, 0, 0);
        let b = TilePos::new(32, 0, 0);
        assert_eq!(map.set(a, RoomId(1)), RoomId::NONE);
        map.set(b, RoomId(1));
        assert_eq!(map.at(a), Some(RoomId(1)));
        assert_eq!(map.at(b.with_level(1)), None);
        assert_eq!(map.chunks().count(), 2);
        assert_eq!(map.count(), 2);
        map.set(b, RoomId::NONE);
        assert_eq!(map.chunks().count(), 1, "an emptied chunk is dropped");
        // Clearing an empty tile allocates nothing and records nothing new.
        map.set(TilePos::new(500, 500, 0), RoomId::NONE);
        let pending = map.take_pending();
        assert_eq!(pending.len(), 2);
        assert!(!map.has_pending());
    }

    #[test]
    fn chunks_travel_as_runs() {
        let mut tiles = Box::new([RoomId::NONE; CHUNK_AREA]);
        for z in 2..6 {
            for x in 3..9 {
                tiles[TilePos::new(x, z, 0).local_index()] = RoomId(7);
            }
        }
        let runs = encode_runs(&tiles);
        assert_eq!(runs.len(), 2 * 4 + 1, "a gap and a row per line, then the rest");
        assert_eq!(decode_runs(&runs).unwrap(), tiles);
        assert!(decode_runs(&[(5, 1)]).is_none(), "short chunks are refused");
        assert!(decode_runs(&[(2000, 1)]).is_none(), "long chunks are refused");

        let text = ron::to_string(&RoomChunkTiles(tiles.clone())).unwrap();
        let back: RoomChunkTiles = ron::from_str(&text).unwrap();
        assert_eq!(back.0, tiles);
    }

    #[test]
    fn diffs_merge_neighbouring_tiles() {
        let mut tiles = Box::new([RoomId::NONE; CHUNK_AREA]);
        tiles[10] = RoomId(2);
        tiles[11] = RoomId(2);
        tiles[12] = RoomId(3);
        let runs = diff_runs(&tiles, &[10, 11, 12, 40]);
        assert_eq!(runs.len(), 3);
        let mut copy = RoomChunkTiles(Box::new([RoomId(9); CHUNK_AREA]));
        copy.apply_diff(&RoomTileDiff(runs)).unwrap();
        assert_eq!(copy.0[11], RoomId(2));
        assert_eq!(copy.0[12], RoomId(3));
        assert_eq!(copy.0[40], RoomId::NONE);
        assert_eq!(copy.0[13], RoomId(9), "untouched tiles stay");
        let bad = RoomTileDiff(vec![TileRun {
            start: 1020,
            len: 10,
            room: RoomId(1),
        }]);
        assert!(copy.apply_diff(&bad).is_err());
    }
}
