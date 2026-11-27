//! Connected regions, in two tiers.
//!
//! Each chunk (32x32 tiles on one level) is split into local regions: tiles
//! connected by steps that stay inside the chunk. Regions in neighbouring
//! chunks are joined where a step crosses the chunk border, and links join
//! regions on different levels. That region graph is about a thousandth the
//! size of the tile grid. Its connected components answer "is there a route
//! at all" in constant time. It is also the natural coarse tier for a
//! hierarchical route search.
//!
//! When tiles change, only their chunks are relabelled and only the borders
//! of those chunks and their neighbours are rescanned. Components are then
//! recomputed over the region graph, which is cheap because it is small.

use crate::map::{Bounds, DIRS, Dims, Links, WALKABLE};

/// No region: the tile is not walkable.
pub(crate) const NO_REGION: u16 = u16::MAX;

/// An edge of the region graph: from a local region of this chunk to a
/// local region of a neighbouring chunk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct RegionEdge {
    pub from: u16,
    pub chunk: u32,
    pub to: u16,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Regions {
    /// Local region per tile, or [`NO_REGION`].
    pub local: Vec<u16>,
    /// Local regions per chunk.
    pub counts: Vec<u16>,
    /// Edges out of each chunk, sorted and without duplicates.
    pub edges: Vec<Vec<RegionEdge>>,
    /// Global region index of each chunk's local region 0.
    pub base: Vec<u32>,
    /// Component of each global region.
    pub component: Vec<u32>,
    /// Component of each global region counting grid steps only, not links:
    /// the part of one level it belongs to.
    pub level_component: Vec<u32>,
    /// Per chunk: its local regions with a tile on the ground at the site's
    /// edge, where walkers arrive. Empty away from the edge.
    pub edge: Vec<Vec<u16>>,
}

impl Regions {
    pub fn total(&self) -> usize {
        self.component.len()
    }

    #[inline]
    pub fn region_of(&self, dims: &Dims, i: usize) -> Option<u32> {
        let local = *self.local.get(i)?;
        if local == NO_REGION {
            return None;
        }
        let (x, z) = dims.xz(i);
        let level = (i / (dims.w as usize * dims.d as usize)) as u8;
        let c = dims.chunk_of(x, z, level);
        Some(self.base[c] + local as u32)
    }

    #[inline]
    pub fn component_of(&self, dims: &Dims, i: usize) -> Option<u32> {
        self.region_of(dims, i).map(|r| self.component[r as usize])
    }

    /// Like [`Regions::component_of`], but through grid steps only.
    #[inline]
    pub fn level_component_of(&self, dims: &Dims, i: usize) -> Option<u32> {
        self.region_of(dims, i)
            .map(|r| self.level_component[r as usize])
    }

    pub fn rebuild(&mut self, dims: &Dims, flags: &[u8], masks: &[u8], links: &Links) {
        let chunks = dims.chunk_count();
        self.local = vec![NO_REGION; dims.tile_count()];
        self.counts = vec![0; chunks];
        self.edges = vec![Vec::new(); chunks];
        self.edge = vec![Vec::new(); chunks];
        for c in 0..chunks {
            self.label_chunk(dims, flags, masks, c);
        }
        for c in 0..chunks {
            self.scan_edges(dims, masks, c);
        }
        self.recompute_components(dims, flags, links);
    }

    /// Relabels `changed` chunks and rescans the borders around them.
    pub fn update(
        &mut self,
        dims: &Dims,
        flags: &[u8],
        masks: &[u8],
        links: &Links,
        changed: &[usize],
    ) {
        for &c in changed {
            self.label_chunk(dims, flags, masks, c);
        }
        let mut rescan: Vec<usize> = changed
            .iter()
            .flat_map(|&c| dims.chunk_neighbourhood(c))
            .collect();
        rescan.sort_unstable();
        rescan.dedup();
        for c in rescan {
            self.scan_edges(dims, masks, c);
        }
        self.recompute_components(dims, flags, links);
    }

    /// Flood-fills the walkable tiles of one chunk using steps that stay in it.
    fn label_chunk(&mut self, dims: &Dims, flags: &[u8], masks: &[u8], c: usize) {
        let b = dims.chunk_bounds(c);
        for (x, z) in b.tiles() {
            self.local[dims.index_xz(x, z, b.level)] = NO_REGION;
        }
        let mut count: u16 = 0;
        let mut stack: Vec<(i32, i32)> = Vec::new();
        for (x, z) in b.tiles() {
            let i = dims.index_xz(x, z, b.level);
            if flags[i] & WALKABLE == 0 || self.local[i] != NO_REGION {
                continue;
            }
            self.local[i] = count;
            stack.push((x, z));
            while let Some((x, z)) = stack.pop() {
                let mut bits = masks[dims.index_xz(x, z, b.level)];
                while bits != 0 {
                    let dir = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    let (nx, nz) = (x + DIRS[dir].0, z + DIRS[dir].1);
                    if !b.contains_xz(nx, nz) {
                        continue;
                    }
                    let j = dims.index_xz(nx, nz, b.level);
                    if self.local[j] == NO_REGION {
                        self.local[j] = count;
                        stack.push((nx, nz));
                    }
                }
            }
            count += 1;
        }
        self.counts[c] = count;
        // The regions touching the site's edge on the ground.
        let mut edge = std::mem::take(&mut self.edge[c]);
        edge.clear();
        if b.level == 0 && (b.x0 == 0 || b.z0 == 0 || b.x1 == dims.w - 1 || b.z1 == dims.d - 1) {
            for (x, z) in border(b) {
                if x != 0 && z != 0 && x != dims.w - 1 && z != dims.d - 1 {
                    continue;
                }
                let local = self.local[dims.index_xz(x, z, 0)];
                if local != NO_REGION && !edge.contains(&local) {
                    edge.push(local);
                }
            }
        }
        self.edge[c] = edge;
    }

    /// Lists the steps that leave chunk `c` as region graph edges.
    fn scan_edges(&mut self, dims: &Dims, masks: &[u8], c: usize) {
        let b = dims.chunk_bounds(c);
        let mut edges = std::mem::take(&mut self.edges[c]);
        edges.clear();
        for (x, z) in border(b) {
            let i = dims.index_xz(x, z, b.level);
            let from = self.local[i];
            if from == NO_REGION {
                continue;
            }
            let mut bits = masks[i];
            while bits != 0 {
                let dir = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                let (nx, nz) = (x + DIRS[dir].0, z + DIRS[dir].1);
                if b.contains_xz(nx, nz) {
                    continue;
                }
                let j = dims.index_xz(nx, nz, b.level);
                edges.push(RegionEdge {
                    from,
                    chunk: dims.chunk_of(nx, nz, b.level) as u32,
                    to: self.local[j],
                });
            }
        }
        edges.sort_unstable();
        edges.dedup();
        self.edges[c] = edges;
    }

    /// Union-find over the region graph and the links.
    pub fn recompute_components(&mut self, dims: &Dims, flags: &[u8], links: &Links) {
        let chunks = self.counts.len();
        self.base.clear();
        let mut total: u32 = 0;
        for c in 0..chunks {
            self.base.push(total);
            total += self.counts[c] as u32;
        }
        let mut parent: Vec<u32> = (0..total).collect();
        fn find(parent: &mut [u32], mut r: u32) -> u32 {
            while parent[r as usize] != r {
                let up = parent[parent[r as usize] as usize];
                parent[r as usize] = up;
                r = up;
            }
            r
        }
        let union = |parent: &mut Vec<u32>, a: u32, b: u32| {
            let (ra, rb) = (find(parent, a), find(parent, b));
            if ra != rb {
                parent[ra.max(rb) as usize] = ra.min(rb);
            }
        };
        for c in 0..chunks {
            for e in &self.edges[c] {
                let a = self.base[c] + e.from as u32;
                let b = self.base[e.chunk as usize] + e.to as u32;
                union(&mut parent, a, b);
            }
        }
        self.level_component = (0..total).map(|r| find(&mut parent, r)).collect();
        for link in &links.list {
            let (a, b) = (dims.index(link.a), dims.index(link.b));
            if flags[a] & WALKABLE == 0 || flags[b] & WALKABLE == 0 {
                continue;
            }
            if let (Some(ra), Some(rb)) = (self.region_of(dims, a), self.region_of(dims, b)) {
                union(&mut parent, ra, rb);
            }
        }
        self.component = (0..total).map(|r| find(&mut parent, r)).collect();
    }
}

/// The border tiles of a rectangle, each once.
fn border(b: Bounds) -> impl Iterator<Item = (i32, i32)> {
    b.tiles()
        .filter(move |&(x, z)| x == b.x0 || x == b.x1 || z == b.z0 || z == b.z1)
}
