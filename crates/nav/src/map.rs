//! The walkability map: per-tile flags and step masks over the site, built
//! from the grid and the object index and kept current incrementally.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;

use bevy::prelude::*;
use build::ObjectIndex;
use grid::{Chunk, Grid, Layer};
use protocol::build::{PlacedObject, StairsLayout, footprint_rect};
use protocol::coords::{CHUNK_SIZE, ChunkKey, Level, TilePos, TileRect};
use protocol::defs::{GameData, ObjectKind, ObjectLayer};
use protocol::site::Site;

use crate::regions::Regions;
use crate::search::ScratchPool;
use crate::{DIAGONAL_COST, STEP_COST};

// Per-tile flag bits.
pub(crate) const FLOOR: u8 = 1 << 0;
/// A wall stands on the tile's north edge.
pub(crate) const WALL_N: u8 = 1 << 1;
/// A wall stands on the tile's west edge.
pub(crate) const WALL_W: u8 = 1 << 2;
/// A movement-blocking object covers the tile.
pub(crate) const OBJECT: u8 = 1 << 3;
pub(crate) const WALKABLE: u8 = 1 << 4;
/// One end of at least one [`NavLink`].
pub(crate) const LINKED: u8 = 1 << 5;
/// Kept clear by [`crate::NavBlockers`].
pub(crate) const BLOCKED: u8 = 1 << 6;

// Per-tile doorway bits, in [`NavGrid::doors`]. A doorway is a passable wall
// type: an orthogonal step through it is open, but its posts stand at both
// ends of its edge, so no diagonal step passes either end.
/// A doorway stands on the tile's north edge.
pub(crate) const DOOR_N: u8 = 1 << 0;
/// A doorway stands on the tile's west edge.
pub(crate) const DOOR_W: u8 = 1 << 1;
/// A doorway ends at the tile's north-west corner: its post stands there.
/// Worked out from the doorway bits of the tile and its west and north
/// neighbours.
pub(crate) const POST: u8 = 1 << 2;

/// Which wall types walkers can step through, by [`protocol::build::WallId`]
/// value. Unknown types are solid.
pub(crate) fn passable_walls(data: &GameData) -> [bool; 256] {
    let mut table = [false; 256];
    for id in data.wall_ids() {
        table[id.0 as usize] = data.wall_passable(id);
    }
    table
}

/// The eight steps, orthogonal first: north, east, south, west, then
/// north-east, south-east, south-west, north-west. Bit `i` of a step mask is
/// the step `DIRS[i]`.
pub(crate) const DIRS: [(i32, i32); 8] = [
    (0, -1),
    (1, 0),
    (0, 1),
    (-1, 0),
    (1, -1),
    (1, 1),
    (-1, 1),
    (-1, -1),
];

/// Cost of each step in [`DIRS`].
pub(crate) const DIR_COSTS: [u32; 8] = [
    STEP_COST,
    STEP_COST,
    STEP_COST,
    STEP_COST,
    DIAGONAL_COST,
    DIAGONAL_COST,
    DIAGONAL_COST,
    DIAGONAL_COST,
];

/// The [`DIRS`] index of a step, if it is one.
pub(crate) fn dir_of(dx: i32, dz: i32) -> Option<usize> {
    DIRS.iter().position(|&d| d == (dx, dz))
}

/// Octile distance: the cost of the shortest unobstructed route.
pub(crate) fn octile(dx: i32, dz: i32) -> u32 {
    let (dx, dz) = (dx.unsigned_abs(), dz.unsigned_abs());
    let (lo, hi) = if dx < dz { (dx, dz) } else { (dz, dx) };
    STEP_COST * hi + (DIAGONAL_COST - STEP_COST) * lo
}

/// The shape of the site in tiles and chunks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Dims {
    pub w: i32,
    pub d: i32,
    pub levels: Level,
    /// Chunks along X and Z.
    pub cw: i32,
    pub cd: i32,
}

impl Dims {
    pub fn new(w: i32, d: i32, levels: Level) -> Self {
        let (w, d) = (w.max(0), d.max(0));
        // Searches pack coordinates into 16 bits.
        assert!(
            w <= u16::MAX as i32 && d <= u16::MAX as i32,
            "site too large"
        );
        Self {
            w,
            d,
            levels,
            cw: (w + CHUNK_SIZE - 1) / CHUNK_SIZE,
            cd: (d + CHUNK_SIZE - 1) / CHUNK_SIZE,
        }
    }

    pub fn of_site(site: &Site) -> Self {
        Self::new(site.size_x, site.size_z, site.levels)
    }

    pub fn tile_count(&self) -> usize {
        self.w as usize * self.d as usize * self.levels as usize
    }

    pub fn chunk_count(&self) -> usize {
        self.cw as usize * self.cd as usize * self.levels as usize
    }

    #[inline]
    pub fn contains_xz(&self, x: i32, z: i32) -> bool {
        x >= 0 && z >= 0 && x < self.w && z < self.d
    }

    #[inline]
    pub fn contains(&self, t: TilePos) -> bool {
        t.level < self.levels && self.contains_xz(t.x, t.z)
    }

    /// Index of a tile in the per-tile arrays. The tile must be inside.
    #[inline]
    pub fn index_xz(&self, x: i32, z: i32, level: Level) -> usize {
        (level as usize * self.d as usize + z as usize) * self.w as usize + x as usize
    }

    #[inline]
    pub fn index(&self, t: TilePos) -> usize {
        self.index_xz(t.x, t.z, t.level)
    }

    /// Index of a tile, or `None` outside the site.
    #[inline]
    pub fn try_index(&self, t: TilePos) -> Option<usize> {
        self.contains(t).then(|| self.index(t))
    }

    #[inline]
    pub fn xz(&self, i: usize) -> (i32, i32) {
        let w = self.w as usize;
        ((i % w) as i32, ((i / w) % self.d as usize) as i32)
    }

    pub fn tile(&self, i: usize) -> TilePos {
        let w = self.w as usize;
        let d = self.d as usize;
        let rest = i / w;
        TilePos::new((i % w) as i32, (rest % d) as i32, (rest / d) as Level)
    }

    /// Index of a chunk in the per-chunk arrays, or `None` outside the site.
    pub fn chunk_index(&self, key: ChunkKey) -> Option<usize> {
        (key.level < self.levels
            && key.cx >= 0
            && key.cz >= 0
            && key.cx < self.cw
            && key.cz < self.cd)
            .then(|| {
                (key.level as usize * self.cd as usize + key.cz as usize) * self.cw as usize
                    + key.cx as usize
            })
    }

    /// The chunk holding an inside tile.
    #[inline]
    pub fn chunk_of(&self, x: i32, z: i32, level: Level) -> usize {
        (level as usize * self.cd as usize + (z / CHUNK_SIZE) as usize) * self.cw as usize
            + (x / CHUNK_SIZE) as usize
    }

    pub fn chunk_key(&self, c: usize) -> ChunkKey {
        let cw = self.cw as usize;
        let cd = self.cd as usize;
        let rest = c / cw;
        ChunkKey::new((c % cw) as i32, (rest % cd) as i32, (rest / cd) as Level)
    }

    /// The tiles of a chunk, clipped to the site.
    pub fn chunk_bounds(&self, c: usize) -> Bounds {
        let origin = self.chunk_key(c).origin();
        Bounds {
            level: origin.level,
            x0: origin.x,
            z0: origin.z,
            x1: (origin.x + CHUNK_SIZE - 1).min(self.w - 1),
            z1: (origin.z + CHUNK_SIZE - 1).min(self.d - 1),
        }
    }

    /// The chunks around chunk `c` on its level, itself included.
    pub fn chunk_neighbourhood(&self, c: usize) -> impl Iterator<Item = usize> + '_ {
        let key = self.chunk_key(c);
        (-1..=1)
            .flat_map(move |dz| (-1..=1).filter_map(move |dx| self.chunk_index(key.offset(dx, dz))))
    }
}

/// An inclusive rectangle of tiles on one level, inside the site.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Bounds {
    pub level: Level,
    pub x0: i32,
    pub z0: i32,
    pub x1: i32,
    pub z1: i32,
}

impl Bounds {
    /// `rect` clipped to the site, or `None` if nothing is left.
    pub fn clip(rect: TileRect, dims: &Dims) -> Option<Self> {
        let b = Self {
            level: rect.level,
            x0: rect.min_x.max(0),
            z0: rect.min_z.max(0),
            x1: rect.max_x.min(dims.w - 1),
            z1: rect.max_z.min(dims.d - 1),
        };
        (rect.level < dims.levels && b.x0 <= b.x1 && b.z0 <= b.z1).then_some(b)
    }

    /// Grown by `n` tiles on every side, clipped to the site.
    pub fn grow(self, n: i32, dims: &Dims) -> Self {
        Self {
            level: self.level,
            x0: (self.x0 - n).max(0),
            z0: (self.z0 - n).max(0),
            x1: (self.x1 + n).min(dims.w - 1),
            z1: (self.z1 + n).min(dims.d - 1),
        }
    }

    #[inline]
    pub fn contains_xz(&self, x: i32, z: i32) -> bool {
        x >= self.x0 && x <= self.x1 && z >= self.z0 && z <= self.z1
    }

    pub fn tiles(self) -> impl Iterator<Item = (i32, i32)> {
        (self.z0..=self.z1).flat_map(move |z| (self.x0..=self.x1).map(move |x| (x, z)))
    }
}

/// A connection between two tiles that are not grid neighbours, usually on
/// different levels. Each stairs object makes one, from its entry tile to
/// its landing tile; lifts will be links too. A link can be used in both
/// directions while both ends are walkable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NavLink {
    pub a: TilePos,
    pub b: TilePos,
    /// Cost of crossing, never below the octile distance between the ends.
    pub cost: u32,
    /// The stairs object that makes this link, if stairs do.
    pub stairs: Option<(Entity, StairsLayout)>,
}

/// Route cost of climbing stairs: their real walking length.
pub(crate) fn stairs_cost(layout: &StairsLayout) -> u32 {
    (layout.walk_length() * STEP_COST as f32).round() as u32
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Links {
    pub list: Vec<NavLink>,
    /// Tile index to `(other end index, cost)`.
    pub by_tile: HashMap<u32, Vec<(u32, u32)>>,
    /// Highest link cost, for bucket queues.
    pub max_cost: u32,
}

impl Links {
    pub fn at(&self, i: usize) -> &[(u32, u32)] {
        self.by_tile.get(&(i as u32)).map_or(&[], Vec::as_slice)
    }
}

/// What the map is built from. Borrowed from the world by the plugin; tests
/// and tools can fill it in by hand.
pub struct NavSources<'a> {
    pub site: &'a Site,
    pub grid: &'a Grid,
    pub objects: &'a ObjectIndex,
    pub data: &'a GameData,
}

impl NavSources<'_> {
    /// Whether a placed object keeps agents out of its tiles. Objects with an
    /// unknown definition block, which is the definitions' default too.
    pub fn blocks(&self, object: &PlacedObject) -> bool {
        self.data
            .object(&object.def)
            .is_none_or(|def| def.blocks_movement)
    }

    /// The layout of a placed object if it is stairs.
    pub fn stairs(&self, object: &PlacedObject) -> Option<StairsLayout> {
        self.data
            .object(&object.def)
            .is_some_and(|def| def.kind == ObjectKind::Stairs)
            .then(|| StairsLayout::of(object))
    }

    /// Whether a placed object is a landing pad, where ships set visitors
    /// down.
    pub fn is_pad(&self, object: &PlacedObject) -> bool {
        self.data
            .object(&object.def)
            .is_some_and(|def| def.kind == ObjectKind::LandingPad)
    }

    fn object_blocks_tile(&self, tile: TilePos) -> bool {
        [ObjectLayer::Standard, ObjectLayer::Ground]
            .into_iter()
            .filter_map(|layer| self.objects.at(tile, layer))
            .filter_map(|entity| self.objects.get(entity))
            .any(|object| self.blocks(object))
    }
}

/// Entries kept in the [`ChangeLog`].
const LOG_ENTRIES: usize = 256;
/// Tiles kept in the [`ChangeLog`] over all its entries.
const LOG_TILES: usize = 1 << 20;

/// The tiles each recent revision changed, so a flow field can tell whether
/// it is affected and repair itself instead of starting again.
#[derive(Clone, Debug, Default)]
pub(crate) struct ChangeLog {
    /// `(revision after the change, tiles whose walkability, steps or links
    /// changed)`, oldest first.
    entries: VecDeque<(u64, Vec<u32>)>,
    /// Changes up to this revision are not recorded: a rebuild, or entries
    /// dropped to bound memory.
    horizon: u64,
    tiles: usize,
}

impl ChangeLog {
    fn record(&mut self, revision: u64, mut tiles: Vec<u32>) {
        tiles.sort_unstable();
        tiles.dedup();
        self.tiles += tiles.len();
        self.entries.push_back((revision, tiles));
        while self.entries.len() > LOG_ENTRIES || self.tiles > LOG_TILES {
            let Some((revision, tiles)) = self.entries.pop_front() else {
                break;
            };
            self.tiles -= tiles.len();
            self.horizon = revision;
        }
    }

    fn reset(&mut self, revision: u64) {
        self.entries.clear();
        self.tiles = 0;
        self.horizon = revision;
    }

    /// The tiles changed after `revision`, possibly repeated, or `None` if
    /// the log does not reach back that far.
    pub fn since(&self, revision: u64) -> Option<impl Iterator<Item = u32> + '_> {
        (revision >= self.horizon).then(|| {
            self.entries
                .iter()
                .filter(move |(r, _)| *r > revision)
                .flat_map(|(_, tiles)| tiles.iter().copied())
        })
    }

    /// How many tiles changed after `revision`, counting repeats.
    pub fn count_since(&self, revision: u64) -> Option<usize> {
        (revision >= self.horizon).then(|| {
            self.entries
                .iter()
                .filter(|(r, _)| *r > revision)
                .map(|(_, tiles)| tiles.len())
                .sum()
        })
    }
}

/// What changed since the map was last brought up to date.
#[derive(Clone, Debug, Default)]
pub struct NavChanges {
    chunks: HashSet<ChunkKey>,
    rects: Vec<TileRect>,
    blocked: Vec<(TilePos, bool)>,
}

impl NavChanges {
    /// A grid chunk changed: floors or walls.
    pub fn chunk(&mut self, key: ChunkKey) {
        self.chunks.insert(key);
    }

    /// Objects appeared or disappeared over these tiles.
    pub fn tiles(&mut self, rect: TileRect) {
        self.rects.push(rect);
    }

    /// A [`crate::NavBlockers`] tile became blocked or clear. The map keeps
    /// the blocked tiles it is told about, also across rebuilds.
    pub fn blocked(&mut self, tile: TilePos, blocked: bool) {
        self.blocked.push((tile, blocked));
    }

    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty() && self.rects.is_empty() && self.blocked.is_empty()
    }

    pub fn clear(&mut self) {
        self.chunks.clear();
        self.rects.clear();
        self.blocked.clear();
    }
}

/// Which tiles can be walked and which steps between them are allowed, with
/// connected regions for cheap reachability tests. The server keeps it in
/// step with the grid and the placed objects; see the crate docs.
///
/// Read it from any system with `Res<NavGrid>`. Queries take `&self` and can
/// run in parallel.
#[derive(Resource, Default)]
pub struct NavGrid {
    pub(crate) dims: Dims,
    pub(crate) revision: u64,
    pub(crate) built: bool,
    /// [`FLOOR`], [`WALL_N`], ... per tile. The wall bits are solid walls
    /// only; doorways are in `doors`.
    pub(crate) flags: Vec<u8>,
    /// [`DOOR_N`], [`DOOR_W`] and [`POST`] per tile.
    pub(crate) doors: Vec<u8>,
    /// Edges with a doorway, so maps without any skip the posts.
    pub(crate) door_count: usize,
    /// Allowed steps per tile, one bit per [`DIRS`] entry.
    pub(crate) masks: Vec<u8>,
    pub(crate) regions: Regions,
    pub(crate) links: Links,
    /// Tiles kept clear by [`crate::NavBlockers`], as last told.
    pub(crate) blocked: HashSet<TilePos>,
    pub(crate) log: ChangeLog,
    /// Search scratch arrays, reused between queries.
    pub(crate) scratch: ScratchPool,
    /// How connectivity has changed: see [`NavGrid::regions_revision`].
    pub(crate) connectivity: Connectivity,
    /// Per connected component: whether it reaches outdoors.
    pub(crate) outdoor: Vec<bool>,
    /// Landing pads on the map, by object: where ships set visitors down.
    pub(crate) pads: HashMap<Entity, TileRect>,
}

/// Counters of how the connected components of the map have changed. Each
/// bumps when its kind of change happens; see [`NavGrid::regions_revision`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Connectivity {
    /// Bumps on any change below, and on a rebuild.
    pub any: u64,
    /// Two tiles that could reach each other no longer can.
    pub split: u64,
    /// Two tiles that could not reach each other now can.
    pub joined: u64,
    /// Which tiles reach outdoors changed without a split or a join: a
    /// landing pad came or went, or the site's edge was blocked or cleared.
    pub outdoors: u64,
}

impl fmt::Debug for NavGrid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NavGrid")
            .field("size", &(self.dims.w, self.dims.d, self.dims.levels))
            .field("revision", &self.revision)
            .field("regions", &self.regions.total())
            .field("links", &self.links.list.len())
            .finish()
    }
}

impl NavGrid {
    /// Builds the map from scratch.
    pub fn build(src: &NavSources) -> Self {
        let mut nav = Self::default();
        nav.rebuild(src);
        nav
    }

    /// Takes up the revision counters of a saved game once the map has been
    /// built again from the loaded grid, so routes, jobs and rooms saved
    /// against those revisions still match: the map is the same map.
    pub(crate) fn take_counters(&mut self, revision: u64, connectivity: Connectivity) {
        self.revision = revision;
        self.connectivity = connectivity;
        self.log.reset(revision);
    }

    /// Whether the map has been built for a site.
    pub fn is_ready(&self) -> bool {
        self.built
    }

    /// Site size the map covers: tiles along X, along Z, and levels.
    pub fn size(&self) -> (i32, i32, Level) {
        (self.dims.w, self.dims.d, self.dims.levels)
    }

    /// Whether the map was built for this site's size.
    pub fn matches_site(&self, site: &Site) -> bool {
        self.built && self.dims == Dims::of_site(site)
    }

    /// Rebuilds everything from the sources. Costs time in proportion to the
    /// whole site; use [`NavGrid::update`] for changes.
    pub fn rebuild(&mut self, src: &NavSources) {
        let dims = Dims::of_site(src.site);
        let n = dims.tile_count();
        self.dims = dims;
        self.flags = vec![0; n];
        self.doors = vec![0; n];
        self.door_count = 0;
        self.masks = vec![0; n];

        let passable = passable_walls(src.data);
        for (key, chunk) in src.grid.chunks() {
            if dims.chunk_index(key).is_some() {
                self.copy_chunk(key, Some(chunk), &passable);
            }
        }
        if self.door_count > 0 {
            for i in 0..n {
                if self.doors[i] & (DOOR_N | DOOR_W) != 0 {
                    let t = dims.tile(i);
                    self.set_posts(Bounds {
                        level: t.level,
                        x0: t.x,
                        z0: t.z,
                        x1: (t.x + 1).min(dims.w - 1),
                        z1: (t.z + 1).min(dims.d - 1),
                    });
                }
            }
        }
        for &tile in &self.blocked {
            if let Some(i) = dims.try_index(tile) {
                self.flags[i] |= BLOCKED;
            }
        }
        let mut blocks: HashMap<&str, bool> = HashMap::new();
        for (_, object) in src.objects.iter() {
            let block = *blocks
                .entry(object.def.as_str())
                .or_insert_with(|| src.blocks(object));
            if block {
                for tile in object.tiles() {
                    if let Some(i) = dims.try_index(tile) {
                        self.flags[i] |= OBJECT;
                    }
                }
            }
        }
        for i in 0..n {
            let level = (i / (dims.w as usize * dims.d as usize)) as Level;
            self.set_walkable(i, level);
        }
        for level in 0..dims.levels {
            for z in 0..dims.d {
                for x in 0..dims.w {
                    let i = dims.index_xz(x, z, level);
                    self.masks[i] = self.compute_mask(x, z, level);
                }
            }
        }
        // Keep hand-made links that still fit; stairs come from the objects.
        let links = std::mem::take(&mut self.links.list);
        self.links = Links::default();
        for link in links {
            if link.stairs.is_none() && dims.contains(link.a) && dims.contains(link.b) {
                self.links.list.push(link);
            }
        }
        self.pads.clear();
        let mut kinds: HashMap<&str, Option<ObjectKind>> = HashMap::new();
        // The object index is a hash map: go through it by where objects
        // stand, so links are numbered the same way every run.
        for (entity, object) in src.objects.iter_sorted() {
            let kind = *kinds
                .entry(object.def.as_str())
                .or_insert_with(|| src.data.object(&object.def).map(|def| def.kind));
            match kind {
                Some(ObjectKind::Stairs) => {
                    self.push_stairs_links(entity, StairsLayout::of(object));
                }
                Some(ObjectKind::LandingPad) => {
                    self.pads
                        .insert(entity, footprint_rect(object.origin, object.size));
                }
                _ => {}
            }
        }
        self.index_links();
        self.regions
            .rebuild(&dims, &self.flags, &self.masks, &self.links);
        self.mark_outdoors();
        self.built = true;
        self.revision += 1;
        self.log.reset(self.revision);
        let c = &mut self.connectivity;
        c.any += 1;
        c.split += 1;
        c.joined += 1;
        c.outdoors += 1;
    }

    /// Adds the links of stairs, one per column, for the columns whose ends
    /// are both on the site. Returns the ends of the links added.
    fn push_stairs_links(&mut self, entity: Entity, layout: StairsLayout) -> Vec<TilePos> {
        let mut ends = Vec::new();
        for column in layout.columns() {
            let (a, b) = (column.entry, column.landing);
            if !self.dims.contains(a) || !self.dims.contains(b) {
                continue;
            }
            self.links.list.push(NavLink {
                a,
                b,
                cost: stairs_cost(&column).max(octile(b.x - a.x, b.z - a.z)),
                stairs: Some((entity, column)),
            });
            ends.extend([a, b]);
        }
        ends
    }

    /// Adds and removes stairs links, and landing pads, for objects that
    /// appeared or went away over `rects`. Returns the ends of every link
    /// added or removed, and whether the pads changed.
    fn update_object_links(&mut self, src: &NavSources, rects: &[Bounds]) -> (Vec<TilePos>, bool) {
        let mut ends = Vec::new();
        if rects.is_empty() {
            return (ends, false);
        }
        // Pads gone, moved, or new over the changed tiles.
        let before = self.pads.len();
        self.pads.retain(|&entity, rect| {
            src.objects.get(entity).is_some_and(|object| {
                src.is_pad(object) && footprint_rect(object.origin, object.size) == *rect
            })
        });
        let mut pads_changed = self.pads.len() != before;
        // Gone: the object was removed or replaced.
        self.links.list.retain(|link| {
            let Some((entity, layout)) = link.stairs else {
                return true;
            };
            let still = src
                .objects
                .get(entity)
                .and_then(|object| src.stairs(object))
                .is_some_and(|flight| flight.columns().any(|column| column == layout));
            if !still {
                ends.extend([link.a, link.b]);
            }
            still
        });
        // New: stairs over the changed tiles that have no link yet.
        let linked: HashSet<Entity> = self
            .links
            .list
            .iter()
            .filter_map(|link| link.stairs.map(|(entity, _)| entity))
            .collect();
        let mut seen: HashSet<Entity> = HashSet::new();
        for b in rects {
            for (x, z) in b.tiles() {
                let tile = TilePos::new(x, z, b.level);
                for layer in [ObjectLayer::Standard, ObjectLayer::Ground] {
                    let Some(entity) = src.objects.at(tile, layer) else {
                        continue;
                    };
                    if !seen.insert(entity) {
                        continue;
                    }
                    let Some(object) = src.objects.get(entity) else {
                        continue;
                    };
                    if src.is_pad(object) && !self.pads.contains_key(&entity) {
                        self.pads
                            .insert(entity, footprint_rect(object.origin, object.size));
                        pads_changed = true;
                    }
                    if linked.contains(&entity) {
                        continue;
                    }
                    if let Some(layout) = src.stairs(object) {
                        ends.extend(self.push_stairs_links(entity, layout));
                    }
                }
            }
        }
        (ends, pads_changed)
    }

    /// Brings the map up to date after `changes`. Costs time in proportion
    /// to the changed chunks and footprints, plus a pass over the chunk
    /// region graph when walkability changed. Rebuilds if the site changed.
    ///
    /// Stairs that appeared or went away over the changed object footprints
    /// add or remove their links here too.
    ///
    /// Returns whether walkability, any step or any link changed, which is
    /// also when [`NavGrid::revision`] bumps.
    pub fn update(&mut self, src: &NavSources, changes: &NavChanges) -> bool {
        if !self.matches_site(src.site) {
            self.rebuild(src);
            return true;
        }
        let dims = self.dims;
        let passable = passable_walls(src.data);
        let mut touched: Vec<Bounds> = Vec::new();
        for &(tile, blocked) in &changes.blocked {
            let known = if blocked {
                !self.blocked.insert(tile)
            } else {
                !self.blocked.remove(&tile)
            };
            if known {
                continue;
            }
            let Some(i) = dims.try_index(tile) else {
                continue;
            };
            if blocked {
                self.flags[i] |= BLOCKED;
            } else {
                self.flags[i] &= !BLOCKED;
            }
            touched.push(Bounds {
                level: tile.level,
                x0: tile.x,
                z0: tile.z,
                x1: tile.x,
                z1: tile.z,
            });
        }
        let doors_before = self.door_count;
        let mut copied: Vec<Bounds> = Vec::new();
        for &key in &changes.chunks {
            if let Some(c) = dims.chunk_index(key) {
                self.copy_chunk(key, src.grid.chunk(key), &passable);
                touched.push(dims.chunk_bounds(c));
                copied.push(dims.chunk_bounds(c));
            }
        }
        if self.door_count > 0 || doors_before > 0 {
            // A doorway's posts are at the corners of its edge, up to one
            // tile east or south of the chunk that stores it.
            for b in copied {
                self.set_posts(b.grow(1, &dims));
            }
        }
        let mut object_rects: Vec<Bounds> = Vec::new();
        for &rect in &changes.rects {
            let Some(b) = Bounds::clip(rect, &dims) else {
                continue;
            };
            for (x, z) in b.tiles() {
                let tile = TilePos::new(x, z, b.level);
                let i = dims.index(tile);
                if src.object_blocks_tile(tile) {
                    self.flags[i] |= OBJECT;
                } else {
                    self.flags[i] &= !OBJECT;
                }
            }
            touched.push(b);
            object_rects.push(b);
        }

        // Tiles whose walkability, steps or links changed, for the log.
        let mut changed_tiles: Vec<u32> = Vec::new();
        let mut changed: HashSet<usize> = HashSet::new();
        for b in &touched {
            for (x, z) in b.tiles() {
                let i = dims.index_xz(x, z, b.level);
                if self.set_walkable(i, b.level) {
                    changed.insert(dims.chunk_of(x, z, b.level));
                    changed_tiles.push(i as u32);
                    if self.flags[i] & LINKED != 0 {
                        // The link across opens or closes too.
                        changed_tiles.extend(self.links.at(i).iter().map(|&(j, _)| j));
                    }
                }
            }
        }
        // A step depends on the 2x2 block around it, so masks change up to
        // one tile outside what changed.
        for b in &touched {
            for (x, z) in b.grow(1, &dims).tiles() {
                let i = dims.index_xz(x, z, b.level);
                let mask = self.compute_mask(x, z, b.level);
                if mask != self.masks[i] {
                    self.masks[i] = mask;
                    changed.insert(dims.chunk_of(x, z, b.level));
                    changed_tiles.push(i as u32);
                }
            }
        }
        let (link_ends, pads_changed) = self.update_object_links(src, &object_rects);
        if changed.is_empty() && link_ends.is_empty() {
            if pads_changed {
                self.mark_outdoors();
                self.connectivity.any += 1;
                self.connectivity.outdoors += 1;
            }
            return false;
        }
        if !link_ends.is_empty() {
            self.index_links();
            changed_tiles.extend(link_ends.iter().map(|&t| dims.index(t) as u32));
        }
        let mut changed: Vec<usize> = changed.into_iter().collect();
        changed.sort_unstable();
        // The components of the changed tiles before relabelling. Any split
        // or join shows between two of them: a step or link that came or
        // went has both ends among them.
        let mut changed_tiles_sorted = changed_tiles.clone();
        changed_tiles_sorted.sort_unstable();
        changed_tiles_sorted.dedup();
        let before: Vec<Option<u32>> = changed_tiles_sorted
            .iter()
            .map(|&i| self.component_of(i as usize))
            .collect();
        // Relabels the changed chunks and always recomputes the components,
        // which is where links join regions.
        self.regions
            .update(&dims, &self.flags, &self.masks, &self.links, &changed);
        self.mark_outdoors();
        self.revision += 1;
        self.note_connectivity(&changed_tiles_sorted, &before, pads_changed);
        self.log.record(self.revision, changed_tiles);
        true
    }

    /// Bumps the [`Connectivity`] counters for an update whose changed
    /// tiles were in components `before` (indexed like `tiles`).
    fn note_connectivity(&mut self, tiles: &[u32], before: &[Option<u32>], pads_changed: bool) {
        let mut old_to_new: HashMap<u32, u32> = HashMap::new();
        let mut new_to_old: HashMap<u32, u32> = HashMap::new();
        let (mut split, mut joined) = (false, false);
        let mut edge_changed = pads_changed;
        for (&i, &old) in tiles.iter().zip(before) {
            let i = i as usize;
            let new = self.component_of(i);
            if old.is_some() != new.is_some() && self.is_anchor(i) {
                edge_changed = true;
            }
            let (Some(old), Some(new)) = (old, new) else {
                continue;
            };
            split |= *old_to_new.entry(old).or_insert(new) != new;
            joined |= *new_to_old.entry(new).or_insert(old) != old;
        }
        let c = &mut self.connectivity;
        if split {
            c.split += 1;
        }
        if joined {
            c.joined += 1;
        }
        if edge_changed && !split && !joined {
            c.outdoors += 1;
        }
        if split || joined || edge_changed {
            c.any += 1;
        }
    }

    /// Whether tile `i` is one walkers arrive by: on the ground at the
    /// site's edge, or on a landing pad.
    fn is_anchor(&self, i: usize) -> bool {
        let tile = self.dims.tile(i);
        (tile.level == 0
            && (tile.x == 0 || tile.z == 0 || tile.x == self.dims.w - 1 || tile.z == self.dims.d - 1))
            || self.pads.values().any(|rect| rect.contains(tile))
    }

    /// Marks the components that reach outdoors: those with a walkable tile
    /// on the ground at the site's edge, or on a landing pad.
    fn mark_outdoors(&mut self) {
        let dims = self.dims;
        let regions = &self.regions;
        let mut outdoor = vec![false; regions.total()];
        // The site's edge, from the regions each chunk found there.
        for (c, locals) in regions.edge.iter().enumerate() {
            for &local in locals {
                let region = regions.base[c] + local as u32;
                outdoor[regions.component[region as usize] as usize] = true;
            }
        }
        let mut mark = |nav: &Self, x: i32, z: i32, level: Level| {
            let i = dims.index_xz(x, z, level);
            if nav.flags[i] & WALKABLE != 0
                && let Some(c) = nav.component_of(i)
            {
                outdoor[c as usize] = true;
            }
        };
        for rect in self.pads.values() {
            if let Some(b) = Bounds::clip(*rect, &dims) {
                for (x, z) in b.tiles() {
                    mark(self, x, z, b.level);
                }
            }
        }
        self.outdoor = outdoor;
    }

    /// Records the blocked tiles in `changes` without touching the map, for
    /// a rebuild that follows.
    pub(crate) fn remember_blocked(&mut self, changes: &NavChanges) {
        for &(tile, blocked) in &changes.blocked {
            if blocked {
                self.blocked.insert(tile);
            } else {
                self.blocked.remove(&tile);
            }
        }
    }

    /// Copies floors, walls and doorways from a grid chunk; `None` means
    /// empty. `passable` says which wall types are doorways.
    fn copy_chunk(&mut self, key: ChunkKey, chunk: Option<&Chunk>, passable: &[bool; 256]) {
        let dims = self.dims;
        let Some(c) = dims.chunk_index(key) else {
            return;
        };
        let b = dims.chunk_bounds(c);
        let origin = key.origin();
        let layers = chunk.map(|chunk| {
            (
                chunk.layer(Layer::Floor),
                chunk.layer(Layer::WallNorth),
                chunk.layer(Layer::WallWest),
            )
        });
        for (x, z) in b.tiles() {
            let local = ((z - origin.z) * CHUNK_SIZE + (x - origin.x)) as usize;
            let mut bits = 0;
            let mut doors = 0;
            if let Some((floor, north, west)) = layers {
                if floor[local] != 0 {
                    bits |= FLOOR;
                }
                match north[local] {
                    0 => {}
                    wall if passable[wall as usize] => doors |= DOOR_N,
                    _ => bits |= WALL_N,
                }
                match west[local] {
                    0 => {}
                    wall if passable[wall as usize] => doors |= DOOR_W,
                    _ => bits |= WALL_W,
                }
            }
            let i = dims.index_xz(x, z, b.level);
            self.flags[i] = (self.flags[i] & !(FLOOR | WALL_N | WALL_W)) | bits;
            // With no doorway anywhere every doorway byte is zero, so a map
            // without them never touches the array.
            if doors != 0 || self.door_count > 0 {
                let old = self.doors[i];
                self.door_count = self.door_count + (doors.count_ones() as usize)
                    - ((old & (DOOR_N | DOOR_W)).count_ones() as usize);
                self.doors[i] = (old & POST) | doors;
            }
        }
    }

    /// Works out the [`POST`] bit of every tile in `b` from the doorways
    /// around its north-west corner.
    fn set_posts(&mut self, b: Bounds) {
        for (x, z) in b.tiles() {
            let post = self.door_xz(x, z, b.level, DOOR_N | DOOR_W)
                || self.door_xz(x - 1, z, b.level, DOOR_N)
                || self.door_xz(x, z - 1, b.level, DOOR_W);
            let i = self.dims.index_xz(x, z, b.level);
            if post {
                self.doors[i] |= POST;
            } else {
                self.doors[i] &= !POST;
            }
        }
    }

    /// Recomputes the walkable bit. Returns whether it changed.
    fn set_walkable(&mut self, i: usize, level: Level) -> bool {
        let f = self.flags[i];
        let walkable = f & (OBJECT | BLOCKED) == 0 && (level == 0 || f & FLOOR != 0);
        let new = if walkable {
            f | WALKABLE
        } else {
            f & !WALKABLE
        };
        self.flags[i] = new;
        new != f
    }

    #[inline]
    pub(crate) fn walk_xz(&self, x: i32, z: i32, level: Level) -> bool {
        self.dims.contains_xz(x, z) && self.flags[self.dims.index_xz(x, z, level)] & WALKABLE != 0
    }

    #[inline]
    fn flag_xz(&self, x: i32, z: i32, level: Level, bit: u8) -> bool {
        self.dims.contains_xz(x, z) && self.flags[self.dims.index_xz(x, z, level)] & bit != 0
    }

    // Single orthogonal steps out of a walkable tile.
    fn open_n(&self, x: i32, z: i32, l: Level) -> bool {
        self.walk_xz(x, z - 1, l) && !self.flag_xz(x, z, l, WALL_N)
    }
    fn open_s(&self, x: i32, z: i32, l: Level) -> bool {
        self.walk_xz(x, z + 1, l) && !self.flag_xz(x, z + 1, l, WALL_N)
    }
    fn open_w(&self, x: i32, z: i32, l: Level) -> bool {
        self.walk_xz(x - 1, z, l) && !self.flag_xz(x, z, l, WALL_W)
    }
    fn open_e(&self, x: i32, z: i32, l: Level) -> bool {
        self.walk_xz(x + 1, z, l) && !self.flag_xz(x + 1, z, l, WALL_W)
    }

    #[inline]
    fn door_xz(&self, x: i32, z: i32, level: Level, bit: u8) -> bool {
        self.dims.contains_xz(x, z) && self.doors[self.dims.index_xz(x, z, level)] & bit != 0
    }

    /// Whether a doorway ends at grid corner `(vx, vz)`: its post stands
    /// there. A corner on the site's east or south edge has no tile, but no
    /// diagonal step passes it either.
    #[inline]
    pub(crate) fn door_post_at(&self, vx: i32, vz: i32, l: Level) -> bool {
        self.door_count > 0 && self.door_xz(vx, vz, l, POST)
    }

    /// The allowed steps out of a tile. A diagonal needs both orthogonal
    /// routes around the corner open, so it never cuts a wall end or the
    /// corner of a blocked tile, and no doorway may end at the corner it
    /// passes, so walkers go through a doorway's opening and never clip its
    /// frame.
    pub(crate) fn compute_mask(&self, x: i32, z: i32, l: Level) -> u8 {
        if !self.walk_xz(x, z, l) {
            return 0;
        }
        let n = self.open_n(x, z, l);
        let e = self.open_e(x, z, l);
        let s = self.open_s(x, z, l);
        let w = self.open_w(x, z, l);
        let ne = n
            && e
            && self.open_e(x, z - 1, l)
            && self.open_n(x + 1, z, l)
            && !self.door_post_at(x + 1, z, l);
        let se = s
            && e
            && self.open_e(x, z + 1, l)
            && self.open_s(x + 1, z, l)
            && !self.door_post_at(x + 1, z + 1, l);
        let sw = s
            && w
            && self.open_w(x, z + 1, l)
            && self.open_s(x - 1, z, l)
            && !self.door_post_at(x, z + 1, l);
        let nw = n
            && w
            && self.open_w(x, z - 1, l)
            && self.open_n(x - 1, z, l)
            && !self.door_post_at(x, z, l);
        [n, e, s, w, ne, se, sw, nw]
            .iter()
            .enumerate()
            .fold(0, |mask, (bit, &open)| mask | ((open as u8) << bit))
    }

    /// Index offsets of the [`DIRS`] steps.
    pub(crate) fn offsets(&self) -> [isize; 8] {
        let w = self.dims.w as isize;
        DIRS.map(|(dx, dz)| dz as isize * w + dx as isize)
    }

    #[inline]
    pub(crate) fn walkable_index(&self, i: usize) -> bool {
        self.flags[i] & WALKABLE != 0
    }

    /// Connected component of a walkable tile.
    #[inline]
    pub(crate) fn component_of(&self, i: usize) -> Option<u32> {
        self.regions.component_of(&self.dims, i)
    }

    fn index_links(&mut self) {
        let dims = self.dims;
        for f in &mut self.flags {
            *f &= !LINKED;
        }
        self.links.by_tile.clear();
        self.links.max_cost = 0;
        for link in &self.links.list {
            let (a, b) = (dims.index(link.a), dims.index(link.b));
            self.links
                .by_tile
                .entry(a as u32)
                .or_default()
                .push((b as u32, link.cost));
            self.links
                .by_tile
                .entry(b as u32)
                .or_default()
                .push((a as u32, link.cost));
            self.flags[a] |= LINKED;
            self.flags[b] |= LINKED;
            self.links.max_cost = self.links.max_cost.max(link.cost);
        }
    }

    /// Joins two tiles, usually on different levels, so routes can pass
    /// between them. The groundwork for stairs and lifts. The cost is raised
    /// to at least the straight-line cost between the ends, which keeps
    /// route searches exact. Returns false if either end is off the site,
    /// the ends are the same tile, or the link exists already.
    #[allow(dead_code)]
    pub(crate) fn add_link(&mut self, a: TilePos, b: TilePos, cost: u32) -> bool {
        if a == b || !self.dims.contains(a) || !self.dims.contains(b) {
            return false;
        }
        if self
            .links
            .list
            .iter()
            .any(|l| (l.a == a && l.b == b) || (l.a == b && l.b == a))
        {
            return false;
        }
        let cost = cost.max(octile(b.x - a.x, b.z - a.z)).max(1);
        self.links.list.push(NavLink {
            a,
            b,
            cost,
            stairs: None,
        });
        self.links_changed(&[a, b]);
        true
    }

    /// Removes the link between two tiles. Returns whether there was one.
    #[allow(dead_code)]
    pub(crate) fn remove_link(&mut self, a: TilePos, b: TilePos) -> bool {
        let before = self.links.list.len();
        self.links
            .list
            .retain(|l| !((l.a == a && l.b == b) || (l.a == b && l.b == a)));
        if self.links.list.len() == before {
            return false;
        }
        self.links_changed(&[a, b]);
        true
    }

    fn links_changed(&mut self, ends: &[TilePos]) {
        self.index_links();
        self.regions
            .recompute_components(&self.dims, &self.flags, &self.links);
        self.mark_outdoors();
        let c = &mut self.connectivity;
        c.any += 1;
        c.split += 1;
        c.joined += 1;
        self.revision += 1;
        let tiles = ends.iter().map(|&t| self.dims.index(t) as u32).collect();
        self.log.record(self.revision, tiles);
    }
}
