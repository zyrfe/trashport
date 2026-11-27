//! Tile-level searches: A* for routes and Dijkstra for flow fields, both
//! with bucket queues (step costs are small integers). They use scratch
//! arrays the size of the map, reset in constant time with a generation
//! stamp, so queries allocate almost nothing. The map keeps a small pool of
//! them, one per query running at the same time, so queries can run on many
//! threads at once.

use std::cell::{Cell, RefCell};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::sync::Mutex;

use protocol::coords::TilePos;

use crate::map::{Bounds, DIR_COSTS, DIRS, LINKED, octile};
use crate::regions::NO_REGION;
use crate::{DIAGONAL_COST, NavGrid};

/// No parent: the start of a search.
pub(crate) const NONE: u32 = u32::MAX;

const STAMP: usize = 0;
const COST: usize = 1;
const PARENT: usize = 2;

#[derive(Default)]
pub(crate) struct Scratch {
    /// Per tile `[stamp, cost, parent]`, together so one cache line serves
    /// all three. Valid only where the stamp is the current generation.
    nodes: Vec<[u32; 3]>,
    generation: u32,
    buckets: Vec<Vec<u64>>,
    /// Tiles settled by the last Dijkstra, in order of distance.
    pub settled: Vec<u32>,
    /// How many nodes the last search expanded.
    pub expanded: usize,
}

impl Scratch {
    fn begin(&mut self, tiles: usize) {
        if self.nodes.len() < tiles {
            // A zeroed allocation is mapped lazily, so only the pages a
            // search touches cost memory.
            self.nodes = vec![[0; 3]; tiles];
            self.generation = 0;
        }
        self.generation = self.generation.wrapping_add(1);
        if self.generation == 0 {
            self.nodes.fill([0; 3]);
            self.generation = 1;
        }
        self.settled.clear();
        self.expanded = 0;
    }

    /// Makes at least `n` empty buckets.
    fn clear_buckets(&mut self, n: usize) {
        if self.buckets.len() < n {
            self.buckets.resize_with(n, Vec::new);
        }
        for bucket in &mut self.buckets {
            bucket.clear();
        }
    }

    /// Records a route to `i` if it is the first or the cheapest so far.
    #[inline]
    fn reach(&mut self, i: usize, cost: u32, parent: u32) -> bool {
        let generation = self.generation;
        let node = &mut self.nodes[i];
        if node[STAMP] != generation || cost < node[COST] {
            *node = [generation, cost, parent];
            true
        } else {
            false
        }
    }

    /// Whether the current search has reached tile `i`.
    #[inline]
    pub fn reached(&self, i: usize) -> bool {
        self.nodes[i][STAMP] == self.generation
    }

    #[inline]
    pub fn cost(&self, i: usize) -> u32 {
        self.nodes[i][COST]
    }

    #[inline]
    pub fn parent(&self, i: usize) -> u32 {
        self.nodes[i][PARENT]
    }

    /// The route ending at `end`, start first.
    pub fn trace(&self, end: usize) -> Vec<u32> {
        let mut route = vec![end as u32];
        let mut at = end;
        while self.parent(at) != NONE {
            at = self.parent(at) as usize;
            route.push(at as u32);
        }
        route.reverse();
        route
    }
}

/// Scratch arrays waiting to be reused, owned by a [`NavGrid`].
#[derive(Default)]
pub(crate) struct ScratchPool(Mutex<Vec<Scratch>>);

thread_local! {
    static SEARCHES: Cell<u64> = const { Cell::new(0) };
    static LAST_EXPANDED: Cell<usize> = const { Cell::new(0) };
}

/// Searches run on this thread so far, for tests that check a query was
/// answered without one.
#[allow(dead_code)]
pub(crate) fn searches() -> u64 {
    SEARCHES.with(|n| n.get())
}

/// Nodes expanded by the last search on this thread. For diagnostics.
#[doc(hidden)]
pub fn last_search_expanded() -> usize {
    LAST_EXPANDED.with(|n| n.get())
}

/// Runs `f` with a set of scratch arrays from the map's pool.
pub(crate) fn with_scratch<R>(nav: &NavGrid, f: impl FnOnce(&mut Scratch) -> R) -> R {
    SEARCHES.with(|n| n.set(n.get() + 1));
    let pool = &nav.scratch.0;
    let mut scratch = pool
        .lock()
        .ok()
        .and_then(|mut free| free.pop())
        .unwrap_or_default();
    let result = f(&mut scratch);
    LAST_EXPANDED.with(|n| n.set(scratch.expanded));
    if let Ok(mut free) = pool.lock() {
        free.push(scratch);
    }
    result
}

/// Where a search may stop, with the heuristic that leads to it.
pub(crate) struct Goals {
    kind: GoalKind,
    /// Lower bounds through links, when a goal is on another level.
    via: Option<Via>,
}

enum GoalKind {
    One {
        index: usize,
        x: i32,
        z: i32,
    },
    Many {
        /// Tile index to the position in the caller's goal list.
        at: HashMap<u32, usize>,
        points: Vec<(i32, i32)>,
        /// Bounding box `(x0, z0, x1, z1)` of all goals, used as the
        /// heuristic when there are many.
        bbox: (i32, i32, i32, i32),
    },
}

/// Above this many goals the heuristic is the distance to their bounding box.
const MAX_POINT_GOALS: usize = 16;
/// Above this many links the heuristic ignores them and routes between
/// levels fall back to the octile distance, which is still exact, only
/// slower. Working the bound out costs about the square of the link ends in
/// one part of a level, once per query, so this is far above any port.
const MAX_VIA_LINKS: usize = 2048;
/// A portal group larger than this is narrowed per chunk (see
/// [`Via::near`]); smaller ones are scanned whole.
const NEAR_LISTS_FROM: usize = 8;
/// A heuristic value meaning "no goal this way".
const FAR: u32 = u32::MAX / 4;

/// Lower bounds through links, for goals on other levels than the start.
///
/// Think of a coarser map where each part of a level reachable without
/// links (a level component) is open floor, crossed at the octile distance,
/// and links join the parts. The cheapest route there never costs more than
/// a real one, and the heuristic is exactly that cost, so it is consistent.
/// It is worked out once per query over the link ends (a Dijkstra from the
/// goals), and per node needs only its level component, found once per
/// expansion.
///
/// The bound at a node is the least, over the link ends ("portals") in its
/// part of the level, of the octile distance to the portal plus the rest of
/// the way from there. With many stairs that is a long list, so for each
/// chunk a search enters the list is narrowed, once, to the portals that can
/// be the least anywhere in that chunk or one tile round it. The bound
/// itself is unchanged, so routes stay exact.
struct Via {
    /// Goals grouped by level component, sorted by component:
    /// `(component, bounding box, points)`.
    goals: Vec<(u32, (i32, i32, i32, i32), Vec<(i32, i32)>)>,
    /// Link ends grouped by level component, sorted by component:
    /// `(component, [(x, z, cost from there to the nearest goal)])`.
    portals: Vec<(u32, Vec<(i32, i32, u32)>)>,
    /// Narrowed portal lists by `(portal group, map chunk)`: their slot in
    /// `lists`.
    near: RefCell<HashMap<(u32, u32), u32>>,
    lists: RefCell<Vec<Vec<(i32, i32, u32)>>>,
}

/// Where a node stands in [`Via`]: its goal and portal groups, and the
/// narrowed list of its chunk if the group has one.
#[derive(Clone, Copy, Default)]
pub(crate) struct ViaAt {
    goals: Option<u32>,
    portals: Option<u32>,
    near: Option<u32>,
}

impl Via {
    fn at(&self, component: Option<u32>, chunk: Option<(u32, Bounds)>) -> ViaAt {
        let Some(c) = component else {
            return ViaAt::default();
        };
        let goals = self
            .goals
            .binary_search_by_key(&c, |g| g.0)
            .ok()
            .map(|i| i as u32);
        let portals = self
            .portals
            .binary_search_by_key(&c, |p| p.0)
            .ok()
            .map(|i| i as u32);
        let near = match (portals, chunk) {
            (Some(p), Some((chunk, bounds)))
                if self.portals[p as usize].1.len() > NEAR_LISTS_FROM =>
            {
                Some(self.near(p, chunk, bounds))
            }
            _ => None,
        };
        ViaAt {
            goals,
            portals,
            near,
        }
    }

    /// The slot of portal group `group` narrowed to `bounds`: every portal
    /// whose least value over the bounds is at most the least of the
    /// portals' greatest values there. Whichever portal gives the bound at a
    /// tile inside passes that test, so the bound is the same.
    fn near(&self, group: u32, chunk: u32, bounds: Bounds) -> u32 {
        if let Some(&slot) = self.near.borrow().get(&(group, chunk)) {
            return slot;
        }
        let list = &self.portals[group as usize].1;
        let corners = [
            (bounds.x0, bounds.z0),
            (bounds.x1, bounds.z0),
            (bounds.x0, bounds.z1),
            (bounds.x1, bounds.z1),
        ];
        let rect = (bounds.x0, bounds.z0, bounds.x1, bounds.z1);
        // Octile distance is convex, so its greatest over a rectangle is at
        // a corner.
        let ceiling = list
            .iter()
            .map(|&(px, pz, rest)| {
                corners
                    .iter()
                    .map(|&(cx, cz)| octile(px - cx, pz - cz))
                    .max()
                    .unwrap_or(0)
                    + rest
            })
            .min()
            .unwrap_or(FAR);
        let kept: Vec<(i32, i32, u32)> = list
            .iter()
            .copied()
            .filter(|&(px, pz, rest)| bbox_octile(rect, px, pz) + rest <= ceiling)
            .collect();
        let mut lists = self.lists.borrow_mut();
        let slot = lists.len() as u32;
        lists.push(kept);
        self.near.borrow_mut().insert((group, chunk), slot);
        slot
    }

    /// The bound straight to the nearest goal in the node's part of a level.
    #[inline]
    fn direct(&self, at: ViaAt, x: i32, z: i32) -> u32 {
        at.goals.map_or(FAR, |g| {
            let (_, bbox, points) = &self.goals[g as usize];
            if points.len() <= MAX_POINT_GOALS {
                points
                    .iter()
                    .map(|&(gx, gz)| octile(gx - x, gz - z))
                    .min()
                    .unwrap_or(FAR)
            } else {
                bbox_octile(*bbox, x, z)
            }
        })
    }

    #[inline]
    fn bound(&self, at: ViaAt, x: i32, z: i32) -> u32 {
        let direct = self.direct(at, x, z);
        let best = |list: &[(i32, i32, u32)]| {
            list.iter()
                .map(|&(px, pz, rest)| octile(px - x, pz - z) + rest)
                .min()
                .unwrap_or(FAR)
        };
        let through = match (at.near, at.portals) {
            (Some(slot), _) => best(&self.lists.borrow()[slot as usize]),
            (None, Some(p)) => best(&self.portals[p as usize].1),
            (None, None) => FAR,
        };
        direct.min(through)
    }
}

fn bbox_octile(bbox: (i32, i32, i32, i32), x: i32, z: i32) -> u32 {
    let dx = (bbox.0 - x).max(x - bbox.2).max(0);
    let dz = (bbox.1 - z).max(z - bbox.3).max(0);
    octile(dx, dz)
}

impl Goals {
    pub fn one(nav: &NavGrid, start: usize, index: usize) -> Self {
        let (x, z) = nav.dims.xz(index);
        let kind = GoalKind::One { index, x, z };
        let mut goals = Goals { kind, via: None };
        goals.via = goals.make_via(nav, start);
        goals
    }

    pub fn many(nav: &NavGrid, start: usize, goals: &[(usize, usize)]) -> Self {
        let mut at = HashMap::with_capacity(goals.len());
        let mut points = Vec::with_capacity(goals.len());
        let mut bbox = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for &(index, position) in goals {
            at.entry(index as u32).or_insert(position);
            let (x, z) = nav.dims.xz(index);
            points.push((x, z));
            bbox = (bbox.0.min(x), bbox.1.min(z), bbox.2.max(x), bbox.3.max(z));
        }
        let kind = GoalKind::Many { at, points, bbox };
        let mut goals = Goals { kind, via: None };
        goals.via = goals.make_via(nav, start);
        goals
    }

    /// The bound through links, when some goal is on another level than the
    /// start and the map has links between levels.
    fn make_via(&self, nav: &NavGrid, start: usize) -> Option<Via> {
        let start_level = nav.dims.tile(start).level;
        let points: Vec<TilePos> = match &self.kind {
            GoalKind::One { index, .. } => vec![nav.dims.tile(*index)],
            GoalKind::Many { at, .. } => at.keys().map(|&i| nav.dims.tile(i as usize)).collect(),
        };
        if points.iter().all(|p| p.level == start_level) {
            return None;
        }
        let part = |t: TilePos| nav.regions.level_component_of(&nav.dims, nav.dims.index(t));
        // Links that can be crossed now, with the level component of each
        // end. All of them: one on a single level may still join two parts.
        let links: Vec<(TilePos, TilePos, u32, u32, u32)> = nav
            .links
            .list
            .iter()
            .filter_map(|link| Some((link.a, link.b, link.cost, part(link.a)?, part(link.b)?)))
            .collect();
        if links.is_empty() || links.len() > MAX_VIA_LINKS {
            return None;
        }
        let mut goals: Vec<(u32, (i32, i32, i32, i32), Vec<(i32, i32)>)> = Vec::new();
        for p in points {
            let Some(c) = part(p) else { continue };
            match goals.iter_mut().find(|g| g.0 == c) {
                Some((_, b, list)) => {
                    *b = (b.0.min(p.x), b.1.min(p.z), b.2.max(p.x), b.3.max(p.z));
                    list.push((p.x, p.z));
                }
                None => goals.push((c, (p.x, p.z, p.x, p.z), vec![(p.x, p.z)])),
            }
        }
        goals.sort_unstable_by_key(|g| g.0);
        let mut via = Via {
            goals,
            portals: Vec::new(),
            near: RefCell::new(HashMap::new()),
            lists: RefCell::new(Vec::new()),
        };
        // Dijkstra over the link ends from the goals: ends 2k and 2k + 1
        // belong to link k; ends in one level component are joined at their
        // octile distance.
        let ends: Vec<(TilePos, u32)> = links
            .iter()
            .flat_map(|&(a, b, _, ca, cb)| [(a, ca), (b, cb)])
            .collect();
        let n = ends.len();
        // The ends of each level component, together: `span[i]` is the
        // range of `by_part` holding end i's part.
        let mut by_part: Vec<usize> = (0..n).collect();
        by_part.sort_unstable_by_key(|&i| ends[i].1);
        let mut span = vec![(0usize, 0usize); n];
        let mut lo = 0;
        while lo < n {
            let c = ends[by_part[lo]].1;
            let hi = lo + by_part[lo..].iter().take_while(|&&i| ends[i].1 == c).count();
            for &i in &by_part[lo..hi] {
                span[i] = (lo, hi);
            }
            lo = hi;
        }
        // No portals yet, so this is the distance straight to a goal.
        let mut bound: Vec<u32> = ends
            .iter()
            .map(|&(e, c)| via.direct(via.at(Some(c), None), e.x, e.z))
            .collect();
        let mut done = vec![false; n];
        let mut open: BinaryHeap<Reverse<(u32, usize)>> = bound
            .iter()
            .enumerate()
            .filter(|&(_, &b)| b < FAR)
            .map(|(i, &b)| Reverse((b, i)))
            .collect();
        while let Some(Reverse((b, u))) = open.pop() {
            if done[u] || b != bound[u] {
                continue;
            }
            done[u] = true;
            let other = u ^ 1;
            let across = b + links[u / 2].2;
            if across < bound[other] {
                bound[other] = across;
                open.push(Reverse((across, other)));
            }
            let eu = ends[u].0;
            let (lo, hi) = span[u];
            for &v in &by_part[lo..hi] {
                if done[v] {
                    continue;
                }
                let ev = ends[v].0;
                let walk = b + octile(ev.x - eu.x, ev.z - eu.z);
                if walk < bound[v] {
                    bound[v] = walk;
                    open.push(Reverse((walk, v)));
                }
            }
        }
        let mut portals: Vec<(u32, Vec<(i32, i32, u32)>)> = Vec::new();
        for (k, link) in links.iter().enumerate() {
            for (near, far) in [(2 * k, 2 * k + 1), (2 * k + 1, 2 * k)] {
                // Keep an end only where crossing its own link is the best
                // way on. Otherwise a goal or another end in its part of the
                // level is nearer, and that term is never larger anywhere.
                let rest = link.2.saturating_add(bound[far]);
                if bound[far] >= FAR || rest > bound[near] {
                    continue;
                }
                let (e, c) = ends[near];
                match portals.iter_mut().find(|p| p.0 == c) {
                    Some((_, list)) => list.push((e.x, e.z, rest)),
                    None => portals.push((c, vec![(e.x, e.z, rest)])),
                }
            }
        }
        portals.sort_unstable_by_key(|p| p.0);
        via.portals = portals;
        Some(via)
    }

    /// The octile bound to the nearest goal, ignoring levels.
    #[inline]
    fn flat(&self, x: i32, z: i32) -> u32 {
        match &self.kind {
            GoalKind::One { x: gx, z: gz, .. } => octile(gx - x, gz - z),
            GoalKind::Many { points, bbox, .. } => {
                if points.len() <= MAX_POINT_GOALS {
                    points
                        .iter()
                        .map(|&(gx, gz)| octile(gx - x, gz - z))
                        .min()
                        .unwrap_or(0)
                } else {
                    bbox_octile(*bbox, x, z)
                }
            }
        }
    }

    /// The position in the caller's goal list, if `i` is a goal.
    #[inline]
    fn hit(&self, i: usize) -> Option<usize> {
        match &self.kind {
            GoalKind::One { index, .. } => (*index == i).then_some(0),
            GoalKind::Many { at, .. } => at.get(&(i as u32)).copied(),
        }
    }
}

/// A route found by [`astar`].
pub(crate) struct Route {
    /// Position of the goal reached in the caller's goal list.
    pub goal: usize,
    pub tiles: Vec<u32>,
    #[allow(dead_code)]
    pub cost: u32,
}

/// An open-list entry: tile index and coordinates, so a pop needs no division.
#[inline]
fn entry(i: usize, x: i32, z: i32) -> u64 {
    (i as u64) << 32 | (x as u64) << 16 | z as u64
}

#[inline]
fn unpack(e: u64) -> (usize, i32, i32) {
    (
        (e >> 32) as usize,
        ((e >> 16) & 0xffff) as i32,
        (e & 0xffff) as i32,
    )
}

/// A* from `start` to the cheapest of `goals`, optionally confined to the
/// chunks marked in `allowed`.
///
/// The open list is a ring of buckets indexed by `f`. Step costs are small
/// integers and the heuristic is consistent, so `f` never falls and rises by
/// at most twice the largest step per expansion: every open node fits in a
/// window of that width above the current `f`, and push and pop are O(1).
/// Each bucket is a stack, so among equal `f` the newest (usually deepest)
/// node goes first, which keeps searches in open ground narrow.
pub(crate) fn astar(
    nav: &NavGrid,
    start: usize,
    goals: &Goals,
    allowed: Option<&[bool]>,
) -> Option<Route> {
    // One copy of the search per kind of heuristic, so the common case of
    // one goal on the same level runs the plain octile loop.
    match (&goals.kind, &goals.via) {
        (GoalKind::One { x, z, .. }, None) => {
            astar_with(nav, start, goals, &OneFlat { x: *x, z: *z }, allowed)
        }
        (_, None) => astar_with(nav, start, goals, &ManyFlat(goals), allowed),
        (_, Some(via)) => {
            let through = Through {
                goals,
                via,
                last: Cell::new(None),
            };
            astar_with(nav, start, goals, &through, allowed)
        }
    }
}

/// A heuristic for [`astar_with`]. `At` is what it needs to know about a
/// node beyond its coordinates, found once per expansion: a grid step stays
/// in the same place for it, a link may not.
trait Heuristic {
    type At: Copy + Default;
    fn at(&self, nav: &NavGrid, i: usize, x: i32, z: i32) -> Self::At;
    fn h(&self, x: i32, z: i32, at: Self::At) -> u32;
}

/// One goal, levels ignored.
struct OneFlat {
    x: i32,
    z: i32,
}

impl Heuristic for OneFlat {
    type At = ();
    #[inline(always)]
    fn at(&self, _: &NavGrid, _: usize, _: i32, _: i32) {}
    #[inline(always)]
    fn h(&self, x: i32, z: i32, _: ()) -> u32 {
        octile(self.x - x, self.z - z)
    }
}

/// Several goals, levels ignored.
struct ManyFlat<'a>(&'a Goals);

impl Heuristic for ManyFlat<'_> {
    type At = ();
    #[inline(always)]
    fn at(&self, _: &NavGrid, _: usize, _: i32, _: i32) {}
    #[inline(always)]
    fn h(&self, x: i32, z: i32, _: ()) -> u32 {
        self.0.flat(x, z)
    }
}

/// Goals on other levels, bounded through links. Remembers the last level
/// component it looked up, since a search mostly stays in one.
struct Through<'a> {
    goals: &'a Goals,
    via: &'a Via,
    /// `(level component, chunk, where it stands)` of the last lookup.
    last: Cell<Option<(u32, u32, ViaAt)>>,
}

impl Heuristic for Through<'_> {
    type At = ViaAt;
    #[inline(always)]
    fn at(&self, nav: &NavGrid, i: usize, x: i32, z: i32) -> ViaAt {
        let dims = &nav.dims;
        let local = nav.regions.local[i];
        if local == NO_REGION {
            return ViaAt::default();
        }
        let level = (i / (dims.w as usize * dims.d as usize)) as u8;
        let chunk = dims.chunk_of(x, z, level);
        let region = nav.regions.base[chunk] + local as u32;
        let part = nav.regions.level_component[region as usize];
        let chunk = chunk as u32;
        if let Some((last, last_chunk, at)) = self.last.get()
            && last == part
            && (at.near.is_none() || last_chunk == chunk)
        {
            return at;
        }
        // Narrowed for the chunk and one tile round it, which holds every
        // grid neighbour the bound is asked for from here.
        let bounds = dims.chunk_bounds(chunk as usize).grow(1, dims);
        let at = self.via.at(Some(part), Some((chunk, bounds)));
        self.last.set(Some((part, chunk, at)));
        at
    }
    #[inline(always)]
    fn h(&self, x: i32, z: i32, at: ViaAt) -> u32 {
        let best = self.via.bound(at, x, z);
        if best < FAR {
            best
        } else {
            self.goals.flat(x, z)
        }
    }
}

fn astar_with<H: Heuristic>(
    nav: &NavGrid,
    start: usize,
    goals: &Goals,
    heuristic: &H,
    allowed: Option<&[bool]>,
) -> Option<Route> {
    let dims = nav.dims;
    let plane = dims.w as usize * dims.d as usize;
    let offsets = nav.offsets();
    let window = (2 * DIAGONAL_COST.max(nav.links.max_cost) as usize + 1).next_power_of_two();
    let wrap = window - 1;
    let level_of = |i: usize| {
        if allowed.is_some() {
            (i / plane) as u8
        } else {
            0
        }
    };
    with_scratch(nav, |s| {
        s.begin(dims.tile_count());
        s.clear_buckets(window);
        let (sx, sz) = dims.xz(start);
        s.reach(start, 0, NONE);
        let mut f = heuristic.h(sx, sz, heuristic.at(nav, start, sx, sz));
        s.buckets[f as usize & wrap].push(entry(start, sx, sz));
        let mut open = 1usize;
        while open > 0 {
            let Some(e) = s.buckets[f as usize & wrap].pop() else {
                f += 1;
                continue;
            };
            open -= 1;
            let (i, x, z) = unpack(e);
            let g = s.cost(i);
            let here = heuristic.at(nav, i, x, z);
            let level = level_of(i);
            if g + heuristic.h(x, z, here) != f {
                continue; // Reached more cheaply since it was pushed.
            }
            s.expanded += 1;
            if let Some(goal) = goals.hit(i) {
                return Some(Route {
                    goal,
                    tiles: s.trace(i),
                    cost: g,
                });
            }
            let mut bits = nav.masks[i];
            while bits != 0 {
                let dir = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                let (nx, nz) = (x + DIRS[dir].0, z + DIRS[dir].1);
                if let Some(allowed) = allowed
                    && !allowed[dims.chunk_of(nx, nz, level)]
                {
                    continue;
                }
                let j = (i as isize + offsets[dir]) as usize;
                let ng = g + DIR_COSTS[dir];
                if s.reach(j, ng, i as u32) {
                    let nf = ng + heuristic.h(nx, nz, here);
                    debug_assert!(nf >= f, "the heuristic is consistent");
                    s.buckets[nf as usize & wrap].push(entry(j, nx, nz));
                    open += 1;
                }
            }
            if nav.flags[i] & LINKED != 0 {
                for &(j, cost) in nav.links.at(i) {
                    let j = j as usize;
                    if !nav.walkable_index(j) {
                        continue;
                    }
                    let (nx, nz) = dims.xz(j);
                    let link_level = (j / plane) as u8;
                    if let Some(allowed) = allowed
                        && !allowed[dims.chunk_of(nx, nz, link_level)]
                    {
                        continue;
                    }
                    let ng = g + cost;
                    if s.reach(j, ng, i as u32) {
                        let nf = ng + heuristic.h(nx, nz, heuristic.at(nav, j, nx, nz));
                        debug_assert!(nf >= f, "links cost at least their octile length");
                        s.buckets[nf as usize & wrap].push(entry(j, nx, nz));
                        open += 1;
                    }
                }
            }
        }
        None
    })
}

/// Dijkstra outward from `sources` over everything reachable. Calls `f`
/// with the scratch, whose `settled` lists every reached tile and whose
/// `parent` of each points one step back towards the nearest source.
pub(crate) fn flood<R>(nav: &NavGrid, sources: &[usize], f: impl FnOnce(&Scratch) -> R) -> R {
    let dims = nav.dims;
    let offsets = nav.offsets();
    // A power of two above the largest step, so a mask picks the bucket.
    let buckets = (DIAGONAL_COST.max(nav.links.max_cost) as usize + 1).next_power_of_two();
    let wrap = buckets - 1;
    with_scratch(nav, |s| {
        s.begin(dims.tile_count());
        s.clear_buckets(buckets);
        let mut pending = 0usize;
        for &i in sources {
            if s.reach(i, 0, NONE) {
                s.buckets[0].push(i as u64);
                pending += 1;
            }
        }
        let mut current: u32 = 0;
        while pending > 0 {
            let slot = current as usize & wrap;
            // Steps cost at least 1 and less than `buckets`, so nothing is
            // added to the bucket being drained.
            let mut bucket = std::mem::take(&mut s.buckets[slot]);
            pending -= bucket.len();
            for &i in &bucket {
                let i = i as usize;
                if s.cost(i) != current {
                    continue;
                }
                s.settled.push(i as u32);
                s.expanded += 1;
                let mut bits = nav.masks[i];
                while bits != 0 {
                    let dir = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    let j = (i as isize + offsets[dir]) as usize;
                    let ng = current + DIR_COSTS[dir];
                    if s.reach(j, ng, i as u32) {
                        s.buckets[ng as usize & wrap].push(j as u64);
                        pending += 1;
                    }
                }
                if nav.flags[i] & LINKED != 0 {
                    for &(j, cost) in nav.links.at(i) {
                        let j = j as usize;
                        if nav.walkable_index(j) && s.reach(j, current + cost, i as u32) {
                            s.buckets[(current + cost) as usize & wrap].push(j as u64);
                            pending += 1;
                        }
                    }
                }
            }
            bucket.clear();
            s.buckets[slot] = bucket;
            current += 1;
        }
        f(s)
    })
}
