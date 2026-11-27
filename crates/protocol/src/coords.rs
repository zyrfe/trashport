//! Grid coordinates.
//!
//! World space is Bevy's: metres, +Y up. One tile is one metre. Tile `(x, z)`
//! covers world `[x, x + 1] x [z, z + 1]` on the floor of its level. "North" is
//! -Z and "west" is -X.
//!
//! Every coordinate carries a `level`. Level 0 is the ground; each level is
//! [`LEVEL_HEIGHT`] metres above the one below.
//!
//! Walls sit on tile edges. Each edge is stored once, on the tile to its south
//! or east: an [`EdgeAxis::X`] edge at `(x, z)` is the north edge of tile
//! `(x, z)`, and an [`EdgeAxis::Z`] edge at `(x, z)` is its west edge.

use bevy::math::{IVec2, Vec3};
use serde::{Deserialize, Serialize};

/// Tiles per chunk side.
pub const CHUNK_SIZE: i32 = 32;
/// Tiles per chunk.
pub const CHUNK_AREA: usize = (CHUNK_SIZE * CHUNK_SIZE) as usize;
/// Height of one level in metres.
pub const LEVEL_HEIGHT: f32 = 3.0;
/// Wall height in metres.
pub const WALL_HEIGHT: f32 = 3.0;
/// Wall thickness in metres, centred on the grid line.
pub const WALL_THICKNESS: f32 = 0.2;

/// A building level. 0 is the ground.
pub type Level = u8;

/// World height of a level's floor.
pub fn level_floor_y(level: Level) -> f32 {
    level as f32 * LEVEL_HEIGHT
}

/// A tile on a level.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub struct TilePos {
    pub x: i32,
    pub z: i32,
    pub level: Level,
}

impl TilePos {
    pub const fn new(x: i32, z: i32, level: Level) -> Self {
        Self { x, z, level }
    }

    /// The tile containing a world position, on the given level.
    pub fn from_world(point: Vec3, level: Level) -> Self {
        Self::new(point.x.floor() as i32, point.z.floor() as i32, level)
    }

    pub fn offset(self, dx: i32, dz: i32) -> Self {
        Self::new(self.x + dx, self.z + dz, self.level)
    }

    pub fn with_level(self, level: Level) -> Self {
        Self::new(self.x, self.z, level)
    }

    pub fn xz(self) -> IVec2 {
        IVec2::new(self.x, self.z)
    }

    /// The chunk that stores this tile.
    pub fn chunk(self) -> ChunkKey {
        ChunkKey {
            cx: self.x.div_euclid(CHUNK_SIZE),
            cz: self.z.div_euclid(CHUNK_SIZE),
            level: self.level,
        }
    }

    /// Index of this tile inside its chunk's arrays.
    pub fn local_index(self) -> usize {
        let lx = self.x.rem_euclid(CHUNK_SIZE);
        let lz = self.z.rem_euclid(CHUNK_SIZE);
        (lz * CHUNK_SIZE + lx) as usize
    }

    /// World position of the tile's centre, on its level's floor.
    pub fn center(self) -> Vec3 {
        Vec3::new(
            self.x as f32 + 0.5,
            level_floor_y(self.level),
            self.z as f32 + 0.5,
        )
    }

    pub fn north_edge(self) -> Edge {
        Edge::new(self.x, self.z, self.level, EdgeAxis::X)
    }

    pub fn south_edge(self) -> Edge {
        Edge::new(self.x, self.z + 1, self.level, EdgeAxis::X)
    }

    pub fn west_edge(self) -> Edge {
        Edge::new(self.x, self.z, self.level, EdgeAxis::Z)
    }

    pub fn east_edge(self) -> Edge {
        Edge::new(self.x + 1, self.z, self.level, EdgeAxis::Z)
    }

    /// The four edges around this tile: north, east, south, west.
    pub fn edges(self) -> [Edge; 4] {
        [
            self.north_edge(),
            self.east_edge(),
            self.south_edge(),
            self.west_edge(),
        ]
    }
}

/// Identifies one chunk of the grid.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub struct ChunkKey {
    pub cx: i32,
    pub cz: i32,
    pub level: Level,
}

impl ChunkKey {
    pub const fn new(cx: i32, cz: i32, level: Level) -> Self {
        Self { cx, cz, level }
    }

    /// The tile at the chunk's minimum corner.
    pub fn origin(self) -> TilePos {
        TilePos::new(self.cx * CHUNK_SIZE, self.cz * CHUNK_SIZE, self.level)
    }

    /// The tile at a local array index.
    pub fn tile(self, index: usize) -> TilePos {
        let index = index as i32;
        self.origin().offset(index % CHUNK_SIZE, index / CHUNK_SIZE)
    }

    pub fn offset(self, dx: i32, dz: i32) -> Self {
        Self::new(self.cx + dx, self.cz + dz, self.level)
    }
}

/// Direction an edge runs in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum EdgeAxis {
    /// Runs along X, on the line `z`. The north edge of tile `(x, z)`.
    X,
    /// Runs along Z, on the line `x`. The west edge of tile `(x, z)`.
    Z,
}

/// One tile edge, where a wall can stand. Each edge has exactly one `Edge`
/// value, so each is stored once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Edge {
    pub x: i32,
    pub z: i32,
    pub level: Level,
    pub axis: EdgeAxis,
}

impl Edge {
    pub const fn new(x: i32, z: i32, level: Level, axis: EdgeAxis) -> Self {
        Self { x, z, level, axis }
    }

    /// The tile whose arrays store this edge.
    pub fn owner_tile(self) -> TilePos {
        TilePos::new(self.x, self.z, self.level)
    }

    /// The two tiles this edge separates. For an X edge: north then south.
    /// For a Z edge: west then east.
    pub fn tiles(self) -> [TilePos; 2] {
        let owner = self.owner_tile();
        match self.axis {
            EdgeAxis::X => [owner.offset(0, -1), owner],
            EdgeAxis::Z => [owner.offset(-1, 0), owner],
        }
    }

    /// The grid corner where this edge starts (its minimum end).
    pub fn start(self) -> Vertex {
        Vertex::new(self.x, self.z, self.level)
    }

    /// The grid corner where this edge ends (its maximum end).
    pub fn end(self) -> Vertex {
        match self.axis {
            EdgeAxis::X => Vertex::new(self.x + 1, self.z, self.level),
            EdgeAxis::Z => Vertex::new(self.x, self.z + 1, self.level),
        }
    }

    /// World position of the edge's midpoint on its level's floor.
    pub fn center(self) -> Vec3 {
        let y = level_floor_y(self.level);
        match self.axis {
            EdgeAxis::X => Vec3::new(self.x as f32 + 0.5, y, self.z as f32),
            EdgeAxis::Z => Vec3::new(self.x as f32, y, self.z as f32 + 0.5),
        }
    }
}

/// A grid corner, where edges meet. Corner `(x, z)` is at world `(x, z)`.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub struct Vertex {
    pub x: i32,
    pub z: i32,
    pub level: Level,
}

impl Vertex {
    pub const fn new(x: i32, z: i32, level: Level) -> Self {
        Self { x, z, level }
    }

    /// The nearest grid corner to a world position.
    pub fn nearest(point: Vec3, level: Level) -> Self {
        Self::new(point.x.round() as i32, point.z.round() as i32, level)
    }

    /// The four edges that meet at this corner: east, south, west, north.
    pub fn edges(self) -> [Edge; 4] {
        let Self { x, z, level } = self;
        [
            Edge::new(x, z, level, EdgeAxis::X),
            Edge::new(x, z, level, EdgeAxis::Z),
            Edge::new(x - 1, z, level, EdgeAxis::X),
            Edge::new(x, z - 1, level, EdgeAxis::Z),
        ]
    }

    pub fn world(self) -> Vec3 {
        Vec3::new(self.x as f32, level_floor_y(self.level), self.z as f32)
    }
}

/// An inclusive rectangle of tiles on one level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TileRect {
    pub level: Level,
    pub min_x: i32,
    pub min_z: i32,
    pub max_x: i32,
    pub max_z: i32,
}

impl TileRect {
    /// The rectangle spanned by two corner tiles, in any order. Uses `a`'s level.
    pub fn from_corners(a: TilePos, b: TilePos) -> Self {
        Self {
            level: a.level,
            min_x: a.x.min(b.x),
            min_z: a.z.min(b.z),
            max_x: a.x.max(b.x),
            max_z: a.z.max(b.z),
        }
    }

    pub fn single(tile: TilePos) -> Self {
        Self::from_corners(tile, tile)
    }

    pub fn width(&self) -> i32 {
        self.max_x - self.min_x + 1
    }

    pub fn depth(&self) -> i32 {
        self.max_z - self.min_z + 1
    }

    pub fn area(&self) -> usize {
        (self.width().max(0) as usize) * (self.depth().max(0) as usize)
    }

    pub fn contains(&self, tile: TilePos) -> bool {
        tile.level == self.level
            && (self.min_x..=self.max_x).contains(&tile.x)
            && (self.min_z..=self.max_z).contains(&tile.z)
    }

    pub fn tiles(&self) -> impl Iterator<Item = TilePos> + use<> {
        let Self {
            level,
            min_x,
            min_z,
            max_x,
            max_z,
        } = *self;
        (min_z..=max_z).flat_map(move |z| (min_x..=max_x).map(move |x| TilePos::new(x, z, level)))
    }

    /// The edges strictly inside the rectangle (between two of its tiles).
    pub fn interior_edges(&self) -> impl Iterator<Item = Edge> + use<> {
        let rect = *self;
        let x_edges = (rect.min_z + 1..=rect.max_z).flat_map(move |z| {
            (rect.min_x..=rect.max_x).map(move |x| Edge::new(x, z, rect.level, EdgeAxis::X))
        });
        let z_edges = (rect.min_z..=rect.max_z).flat_map(move |z| {
            (rect.min_x + 1..=rect.max_x).map(move |x| Edge::new(x, z, rect.level, EdgeAxis::Z))
        });
        x_edges.chain(z_edges)
    }
}

/// A straight run of edges, as drawn by dragging the wall tool between two
/// grid corners.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct WallRun {
    /// The corner at the minimum end of the run.
    pub start: Vertex,
    pub axis: EdgeAxis,
    /// Number of edges.
    pub len: u16,
}

impl WallRun {
    /// The straight run from `a` towards `b`, along whichever axis `b` is
    /// further along. Uses `a`'s level.
    pub fn between(a: Vertex, b: Vertex) -> Self {
        let dx = (b.x - a.x).abs();
        let dz = (b.z - a.z).abs();
        if dx >= dz {
            Self {
                start: Vertex::new(a.x.min(b.x), a.z, a.level),
                axis: EdgeAxis::X,
                len: dx as u16,
            }
        } else {
            Self {
                start: Vertex::new(a.x, a.z.min(b.z), a.level),
                axis: EdgeAxis::Z,
                len: dz as u16,
            }
        }
    }

    pub fn level(&self) -> Level {
        self.start.level
    }

    pub fn edges(&self) -> impl Iterator<Item = Edge> + use<> {
        let run = *self;
        (0..run.len as i32).map(move |i| match run.axis {
            EdgeAxis::X => Edge::new(run.start.x + i, run.start.z, run.start.level, EdgeAxis::X),
            EdgeAxis::Z => Edge::new(run.start.x, run.start.z + i, run.start.level, EdgeAxis::Z),
        })
    }
}

/// Rotation in quarter turns about +Y. At 0 a model faces +Z (Blender -Y
/// after export); each step turns it 90 degrees so that it faces +X, -Z, -X.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub struct Rotation(u8);

impl Rotation {
    pub const ALL: [Rotation; 4] = [Rotation(0), Rotation(1), Rotation(2), Rotation(3)];

    /// A rotation from any number of quarter turns.
    pub const fn quarter_turns(turns: u8) -> Self {
        Self(turns % 4)
    }

    pub fn turns(self) -> u8 {
        self.0 % 4
    }

    pub fn next(self) -> Self {
        Self::quarter_turns(self.turns() + 1)
    }

    /// Yaw in radians, for `Quat::from_rotation_y`.
    pub fn yaw(self) -> f32 {
        self.turns() as f32 * std::f32::consts::FRAC_PI_2
    }

    /// Whether width and depth swap at this rotation.
    pub fn is_sideways(self) -> bool {
        self.turns() % 2 == 1
    }

    /// The direction the front faces, in tile steps.
    pub fn facing(self) -> IVec2 {
        match self.turns() {
            0 => IVec2::new(0, 1),
            1 => IVec2::new(1, 0),
            2 => IVec2::new(0, -1),
            _ => IVec2::new(-1, 0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_addressing_handles_negative_tiles() {
        let tile = TilePos::new(-1, -33, 2);
        assert_eq!(tile.chunk(), ChunkKey::new(-1, -2, 2));
        assert_eq!(tile.chunk().tile(tile.local_index()), tile);
        let tile = TilePos::new(65, 31, 0);
        assert_eq!(tile.chunk(), ChunkKey::new(2, 0, 0));
        assert_eq!(tile.local_index(), 31 * 32 + 1);
    }

    #[test]
    fn every_edge_has_one_address() {
        let t = TilePos::new(5, 7, 1);
        // A tile's south edge is the north edge of the tile below it.
        assert_eq!(t.south_edge(), t.offset(0, 1).north_edge());
        // A tile's east edge is the west edge of the tile to its right.
        assert_eq!(t.east_edge(), t.offset(1, 0).west_edge());
        // Each edge separates exactly the two tiles that share it.
        assert_eq!(t.north_edge().tiles(), [t.offset(0, -1), t]);
        assert_eq!(t.east_edge().tiles(), [t, t.offset(1, 0)]);
        // The corner sees the edges of its four neighbours.
        let v = Vertex::new(5, 7, 1);
        assert!(v.edges().contains(&t.north_edge()));
        assert!(v.edges().contains(&t.west_edge()));
        assert!(v.edges().contains(&t.offset(-1, 0).north_edge()));
        assert!(v.edges().contains(&t.offset(0, -1).west_edge()));
    }

    #[test]
    fn wall_runs_pick_the_dominant_axis() {
        let run = WallRun::between(Vertex::new(10, 4, 0), Vertex::new(4, 5, 0));
        assert_eq!(run.axis, EdgeAxis::X);
        assert_eq!(run.start, Vertex::new(4, 4, 0));
        assert_eq!(run.edges().count(), 6);
        let last = run.edges().last().unwrap();
        assert_eq!(last.end(), Vertex::new(10, 4, 0));

        let run = WallRun::between(Vertex::new(3, 9, 1), Vertex::new(3, 2, 1));
        assert_eq!(run.axis, EdgeAxis::Z);
        assert_eq!(run.start, Vertex::new(3, 2, 1));
        assert_eq!(run.edges().count(), 7);
    }

    #[test]
    fn rect_interior_edges() {
        let rect = TileRect::from_corners(TilePos::new(2, 2, 0), TilePos::new(3, 4, 0));
        // 2 wide, 3 deep: 2 * 2 horizontal interior edges + 3 vertical ones.
        assert_eq!(rect.interior_edges().count(), 7);
        for edge in rect.interior_edges() {
            let [a, b] = edge.tiles();
            assert!(rect.contains(a) && rect.contains(b));
        }
    }
}
