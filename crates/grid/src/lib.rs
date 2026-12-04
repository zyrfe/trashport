//! The tile grid: chunked byte arrays per level, walls on edges, and their
//! replication.
//!
//! Tiles are not entities. [`Grid`] stores 32x32 chunks of byte arrays, one
//! array per [`Layer`]. Every app has a `Grid`: the server's is authoritative,
//! a client's mirrors it.
//!
//! Replication: each chunk the server has touched is also a replicated entity
//! with [`ChunkCoord`] and [`ChunkLayers`]. Server code changes the `Grid`
//! only; once a frame [`flush_changes`] turns the recorded changes into diffs
//! on those entities. Replicon sends the diffs to clients that have the chunk
//! and a full snapshot to clients that do not, such as one that just joined.
//! Clients copy received chunks back into their `Grid`.
//!
//! Both sides emit [`ChunkChanged`] when a chunk changes, for meshing on the
//! client and for invalidating caches such as pathfinding on the server.

use std::collections::HashMap;

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use net::{is_client, is_server};
use protocol::build::{FloorId, WallId};
use protocol::coords::{CHUNK_AREA, ChunkKey, Edge, EdgeAxis, TilePos, Vertex};
use protocol::defs::GameData;
use protocol::site::Site;
use serde::{Deserialize, Serialize};

pub mod save;

#[derive(Default)]
pub struct GridPlugin {
    /// The map to play on. The first entry of `maps.ron` when `None`.
    pub map: Option<String>,
}

impl Plugin for GridPlugin {
    fn build(&self, app: &mut App) {
        ::save::SaveAppExt::add_save_section::<save::GridSection>(app);
        app.init_resource::<Grid>()
            .init_resource::<ChunkEntities>()
            .insert_resource(MapChoice(self.map.clone()))
            .add_message::<ChunkChanged>()
            .replicate_resource::<Site>()
            .replicate::<ChunkCoord>()
            .replicate_diff::<ChunkLayers>()
            .add_systems(Startup, spawn_site.run_if(is_server))
            .add_systems(
                PostUpdate,
                flush_changes.before(ServerSystems::Send).run_if(is_server),
            )
            .add_systems(
                PreUpdate,
                receive_chunks
                    .after(ClientSystems::Receive)
                    .run_if(is_client),
            );
    }
}

/// One byte array per tile in every chunk.
///
/// To add a per-tile field such as grime or a contamination channel, add a
/// variant here. It gets its own array in every chunk, and [`Grid::get`] and
/// [`Grid::set`] work for it at once. All layers currently replicate as
/// chunk diffs; a field that changes every tick should instead go in its own
/// replicated component sent at a low rate (see the crate docs).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Layer {
    /// [`FloorId`] of the tile.
    Floor = 0,
    /// [`WallId`] on the tile's north edge ([`EdgeAxis::X`]).
    WallNorth = 1,
    /// [`WallId`] on the tile's west edge ([`EdgeAxis::Z`]).
    WallWest = 2,
}

impl Layer {
    pub const COUNT: usize = 3;
    pub const ALL: [Layer; Layer::COUNT] = [Layer::Floor, Layer::WallNorth, Layer::WallWest];

    fn index(self) -> usize {
        self as usize
    }

    /// The layer that stores walls on edges of this axis.
    pub fn for_edge(axis: EdgeAxis) -> Layer {
        match axis {
            EdgeAxis::X => Layer::WallNorth,
            EdgeAxis::Z => Layer::WallWest,
        }
    }
}

/// 32x32 tiles of every [`Layer`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Chunk {
    layers: Vec<Vec<u8>>,
}

impl Default for Chunk {
    fn default() -> Self {
        Self {
            layers: vec![vec![0; CHUNK_AREA]; Layer::COUNT],
        }
    }
}

impl Chunk {
    pub fn get(&self, layer: Layer, index: usize) -> u8 {
        self.layers[layer.index()][index]
    }

    /// Sets a value and returns the old one.
    pub fn set(&mut self, layer: Layer, index: usize, value: u8) -> u8 {
        std::mem::replace(&mut self.layers[layer.index()][index], value)
    }

    /// The whole array of one layer, indexed by [`TilePos::local_index`].
    pub fn layer(&self, layer: Layer) -> &[u8] {
        &self.layers[layer.index()]
    }

    pub fn is_empty(&self) -> bool {
        self.layers
            .iter()
            .all(|layer| layer.iter().all(|&v| v == 0))
    }

    fn apply(&mut self, change: &TileChange) {
        if let Some(slot) = self
            .layers
            .get_mut(change.layer.index())
            .and_then(|layer| layer.get_mut(change.index as usize))
        {
            *slot = change.value;
        }
    }
}

/// One byte changed in one chunk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TileChange {
    pub index: u16,
    pub layer: Layer,
    pub value: u8,
}

/// The grid of every level. Read it anywhere; on the server, change it only
/// through the build crate's commands or other simulation systems, never on
/// a client.
#[derive(Resource, Default, Debug)]
pub struct Grid {
    chunks: HashMap<ChunkKey, Chunk>,
    pending: HashMap<ChunkKey, Vec<TileChange>>,
}

impl Grid {
    pub fn get(&self, layer: Layer, tile: TilePos) -> u8 {
        self.chunks
            .get(&tile.chunk())
            .map_or(0, |chunk| chunk.get(layer, tile.local_index()))
    }

    /// Sets one byte and records it for replication. Returns whether it changed.
    pub fn set(&mut self, layer: Layer, tile: TilePos, value: u8) -> bool {
        let key = tile.chunk();
        let index = tile.local_index();
        let chunk = match self.chunks.get_mut(&key) {
            Some(chunk) => chunk,
            None if value == 0 => return false,
            None => self.chunks.entry(key).or_default(),
        };
        if chunk.set(layer, index, value) == value {
            return false;
        }
        self.pending.entry(key).or_default().push(TileChange {
            index: index as u16,
            layer,
            value,
        });
        true
    }

    pub fn floor(&self, tile: TilePos) -> FloorId {
        FloorId(self.get(Layer::Floor, tile))
    }

    pub fn has_floor(&self, tile: TilePos) -> bool {
        !self.floor(tile).is_none()
    }

    pub fn set_floor(&mut self, tile: TilePos, floor: FloorId) -> bool {
        self.set(Layer::Floor, tile, floor.0)
    }

    pub fn wall(&self, edge: Edge) -> WallId {
        WallId(self.get(Layer::for_edge(edge.axis), edge.owner_tile()))
    }

    pub fn has_wall(&self, edge: Edge) -> bool {
        !self.wall(edge).is_none()
    }

    pub fn set_wall(&mut self, edge: Edge, wall: WallId) -> bool {
        self.set(Layer::for_edge(edge.axis), edge.owner_tile(), wall.0)
    }

    /// The walls meeting at a grid corner.
    pub fn walls_at(&self, vertex: Vertex) -> impl Iterator<Item = (Edge, WallId)> + '_ {
        vertex
            .edges()
            .into_iter()
            .map(|edge| (edge, self.wall(edge)))
            .filter(|(_, wall)| !wall.is_none())
    }

    pub fn chunk(&self, key: ChunkKey) -> Option<&Chunk> {
        self.chunks.get(&key)
    }

    pub fn chunks(&self) -> impl Iterator<Item = (ChunkKey, &Chunk)> {
        self.chunks.iter().map(|(key, chunk)| (*key, chunk))
    }

    /// Replaces a whole chunk without recording a change. Clients use this
    /// to apply replicated chunks.
    pub fn insert_chunk(&mut self, key: ChunkKey, chunk: Chunk) {
        self.chunks.insert(key, chunk);
    }

    /// Whether changes are waiting to be replicated.
    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Chunks with edits awaiting the end-of-frame replication flush.
    pub fn pending_chunks(&self) -> impl Iterator<Item = ChunkKey> + '_ {
        self.pending.keys().copied()
    }

    /// Takes the changes recorded since the last call, per chunk.
    pub fn take_pending(&mut self) -> HashMap<ChunkKey, Vec<TileChange>> {
        std::mem::take(&mut self.pending)
    }

    /// Counts non-empty values of a layer, for logs and tests.
    pub fn count(&self, layer: Layer) -> usize {
        self.chunks
            .values()
            .map(|chunk| chunk.layer(layer).iter().filter(|&&v| v != 0).count())
            .sum()
    }
}

/// Sent when a chunk changed, on the server after recording and on a client
/// after receiving.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChunkChanged(pub ChunkKey);

/// Which chunk a replicated chunk entity carries.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[component(immutable)]
pub struct ChunkCoord(pub ChunkKey);

/// The replicated copy of a chunk's layers. Changed only through replicon's
/// diff API, so clients receive tile changes rather than whole chunks.
#[derive(Component, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChunkLayers(pub Chunk);

impl Diffable for ChunkLayers {
    type Diff = Vec<TileChange>;

    fn apply_diff(&mut self, diff: &Self::Diff) -> Result<()> {
        for change in diff {
            self.0.apply(change);
        }
        Ok(())
    }
}

/// Server: the replicated entity of each chunk.
#[derive(Resource, Default, Debug)]
pub struct ChunkEntities(pub HashMap<ChunkKey, Entity>);

#[derive(Resource)]
struct MapChoice(Option<String>);

fn spawn_site(mut commands: Commands, choice: Res<MapChoice>, data: Res<GameData>) {
    let map = match choice.0.as_deref() {
        Some(id) => data.map(id).unwrap_or_else(|| {
            warn!("unknown map `{id}`, using `{}`", data.maps[0].id);
            &data.maps[0]
        }),
        None => &data.maps[0],
    };
    info!(
        "site: {} ({} x {} tiles, {} levels)",
        map.name, map.size.0, map.size.1, map.levels
    );
    commands.spawn((Site::from_map(map), Replicated));
}

/// Turns the grid's recorded changes into replicated chunk diffs.
pub fn flush_changes(
    mut commands: Commands,
    mut grid: ResMut<Grid>,
    mut entities: ResMut<ChunkEntities>,
    mut changed: MessageWriter<ChunkChanged>,
) {
    if !grid.has_pending() {
        return;
    }
    for (key, changes) in grid.take_pending() {
        changed.write(ChunkChanged(key));
        match entities.0.get(&key) {
            Some(&entity) => {
                commands.entity(entity).apply_diff::<ChunkLayers>(changes);
            }
            None => {
                let chunk = grid.chunk(key).cloned().unwrap_or_default();
                let entity = commands
                    .spawn((Replicated, ChunkCoord(key), ChunkLayers(chunk)))
                    .id();
                entities.0.insert(key, entity);
            }
        }
    }
}

fn receive_chunks(
    chunks: Query<(&ChunkCoord, &ChunkLayers), Changed<ChunkLayers>>,
    mut grid: ResMut<Grid>,
    mut changed: MessageWriter<ChunkChanged>,
) {
    for (coord, layers) in &chunks {
        grid.insert_chunk(coord.0, layers.0.clone());
        changed.write(ChunkChanged(coord.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_spans_chunks_and_levels() {
        let mut grid = Grid::default();
        let a = TilePos::new(31, 0, 0);
        let b = TilePos::new(32, 0, 0);
        let c = TilePos::new(-1, -1, 1);
        assert!(grid.set_floor(a, FloorId(1)));
        assert!(grid.set_floor(b, FloorId(2)));
        assert!(grid.set_floor(c, FloorId(3)));
        assert!(!grid.set_floor(c, FloorId(3)), "same value is not a change");
        assert_eq!(grid.floor(a), FloorId(1));
        assert_eq!(grid.floor(b), FloorId(2));
        assert_eq!(grid.floor(c), FloorId(3));
        assert_eq!(grid.floor(c.with_level(0)), FloorId::NONE);
        assert_eq!(grid.chunks().count(), 3);
        // Clearing an untouched tile does not allocate a chunk.
        assert!(!grid.set_floor(TilePos::new(500, 500, 0), FloorId::NONE));
        assert_eq!(grid.chunks().count(), 3);
        assert_eq!(grid.count(Layer::Floor), 3);
    }

    #[test]
    fn each_edge_is_stored_once() {
        let mut grid = Grid::default();
        let tile = TilePos::new(10, 10, 0);
        grid.set_wall(tile.south_edge(), WallId(1));
        grid.set_wall(tile.east_edge(), WallId(2));
        // The same edges seen from the neighbours.
        assert_eq!(grid.wall(tile.offset(0, 1).north_edge()), WallId(1));
        assert_eq!(grid.wall(tile.offset(1, 0).west_edge()), WallId(2));
        assert_eq!(
            grid.count(Layer::WallNorth) + grid.count(Layer::WallWest),
            2
        );
        // The corner where they meet sees both.
        let corner = Vertex::new(11, 11, 0);
        assert_eq!(grid.walls_at(corner).count(), 2);
        // Walls on a chunk boundary land in the chunk that owns the edge.
        let boundary = TilePos::new(32, 5, 0).west_edge();
        grid.set_wall(boundary, WallId(1));
        assert!(grid.chunk(ChunkKey::new(1, 0, 0)).is_some());
        assert!(grid.has_wall(TilePos::new(31, 5, 0).east_edge()));
    }

    #[test]
    fn changes_are_recorded_per_chunk() {
        let mut grid = Grid::default();
        grid.set_floor(TilePos::new(1, 1, 0), FloorId(1));
        grid.set_floor(TilePos::new(2, 1, 0), FloorId(1));
        grid.set_floor(TilePos::new(40, 1, 0), FloorId(1));
        let pending = grid.take_pending();
        assert_eq!(pending.len(), 2);
        assert_eq!(pending[&ChunkKey::new(0, 0, 0)].len(), 2);
        assert!(!grid.has_pending());
    }

    #[test]
    fn layers_apply_diffs() {
        let mut layers = ChunkLayers(Chunk::default());
        let tile = TilePos::new(3, 4, 0);
        layers
            .apply_diff(&vec![TileChange {
                index: tile.local_index() as u16,
                layer: Layer::WallWest,
                value: 7,
            }])
            .unwrap();
        assert_eq!(layers.0.get(Layer::WallWest, tile.local_index()), 7);
    }
}
