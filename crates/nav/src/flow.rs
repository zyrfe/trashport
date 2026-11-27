//! Shared flow fields for busy destinations.
//!
//! A [`FlowField`] holds, for every tile that can reach a goal, the remaining
//! cost and the next tile to step to. One field serves any number of agents
//! heading to the same place. [`FlowFields`] computes them on demand and
//! caches them by goal.
//!
//! # Keeping fields current
//!
//! The map logs which tiles each revision changed (walkability, steps or
//! links). When the map moves on, a field asks the log:
//!
//! - if no changed tile is one it reaches or one of its goals, nothing it
//!   holds can have changed, and it is current again at no cost. A wall
//!   built in a sealed room, on another level, or in a part of the site the
//!   goal cannot reach leaves the field alone;
//! - otherwise [`FlowFields`] repairs it: the tiles whose route ran through
//!   a change are cleared, and a Dijkstra seeded around the changes refills
//!   them and lowers whatever a new opening made cheaper. The work is in
//!   proportion to the tiles whose distance changed, not to the field;
//! - only when the log does not reach back far enough, or the change is
//!   large, is the field computed again.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use bevy::prelude::*;
use protocol::coords::{CHUNK_AREA, CHUNK_SIZE, TilePos};

use crate::map::{DIR_COSTS, DIRS, Dims, LINKED, dir_of};
use crate::search::{NONE, flood};
use crate::{NavGrid, NavPath};

/// `step` value of a goal tile.
const AT_GOAL: u8 = 254;
/// `step` value of a tile the field does not reach.
const UNREACHED: u8 = 255;
/// `step` value of a tile whose next step crosses a link.
const VIA_LINK: u8 = 8;
/// Field chunk slot of a chunk the field does not reach.
const NO_SLOT: u32 = u32::MAX;
/// Distance of a tile the field does not reach.
const FAR: u32 = u32::MAX;

/// The [`DIRS`] index of the opposite step.
#[inline]
fn opposite(dir: usize) -> usize {
    if dir < 4 {
        (dir + 2) % 4
    } else {
        4 + (dir - 2) % 4
    }
}

/// Distances and next steps towards a goal (or the nearest of several), valid
/// at one map revision. Stored per chunk, only where it reaches.
pub struct FlowField {
    goals: Vec<TilePos>,
    /// The map revision the field is known to be valid at. Moves forward
    /// when the field learns that later changes do not affect it.
    revision: AtomicU64,
    dims: Dims,
    /// Per map chunk: its slot in `dist` and `step`, or [`NO_SLOT`].
    slots: Vec<u32>,
    dist: Vec<u32>,
    /// A [`DIRS`] index, or [`AT_GOAL`], [`UNREACHED`] or [`VIA_LINK`].
    step: Vec<u8>,
    link_next: HashMap<u32, TilePos>,
    reached: usize,
}

impl std::fmt::Debug for FlowField {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FlowField")
            .field("goals", &self.goals)
            .field("revision", &self.revision())
            .field("reached", &self.reached)
            .finish()
    }
}

impl Clone for FlowField {
    fn clone(&self) -> Self {
        Self {
            goals: self.goals.clone(),
            revision: AtomicU64::new(self.revision()),
            dims: self.dims,
            slots: self.slots.clone(),
            dist: self.dist.clone(),
            step: self.step.clone(),
            link_next: self.link_next.clone(),
            reached: self.reached,
        }
    }
}

impl FlowField {
    /// Computes a field towards the nearest of `goals`. Goals that are not
    /// walkable are ignored.
    pub fn compute(nav: &NavGrid, goals: &[TilePos]) -> Self {
        let dims = nav.dims;
        let mut field = FlowField {
            goals: goals.to_vec(),
            revision: AtomicU64::new(nav.revision()),
            dims,
            slots: vec![NO_SLOT; dims.chunk_count()],
            dist: Vec::new(),
            step: Vec::new(),
            link_next: HashMap::new(),
            reached: 0,
        };
        let sources: Vec<usize> = goals
            .iter()
            .filter_map(|&g| dims.try_index(g))
            .filter(|&i| nav.walkable_index(i))
            .collect();
        if sources.is_empty() {
            return field;
        }
        flood(nav, &sources, |s| {
            field.reached = s.settled.len();
            let offsets = nav.offsets();
            let put = |field: &mut FlowField, i: usize, x: i32, z: i32, c: usize| {
                let parent = s.parent(i);
                let step = if parent == NONE {
                    AT_GOAL
                } else if nav.flags[i] & LINKED == 0 {
                    // A grid step: its direction follows from the index difference.
                    let diff = parent as isize - i as isize;
                    offsets.iter().position(|&o| o == diff).unwrap_or(0) as u8
                } else {
                    let (tile, next) = (dims.tile(i), dims.tile(parent as usize));
                    match (next.level == tile.level)
                        .then(|| dir_of(next.x - tile.x, next.z - tile.z))
                        .flatten()
                    {
                        Some(dir) => dir as u8,
                        None => {
                            field.link_next.insert(i as u32, next);
                            VIA_LINK
                        }
                    }
                };
                let at = field.slot(c) * CHUNK_AREA + local_xz(x, z);
                field.dist[at] = s.cost(i);
                field.step[at] = step;
            };
            if s.settled.len() * 8 > dims.tile_count() {
                // Most of the map: walk it chunk by chunk, which needs no
                // division to find each tile's chunk.
                for c in 0..dims.chunk_count() {
                    let b = dims.chunk_bounds(c);
                    for z in b.z0..=b.z1 {
                        let row = dims.index_xz(0, z, b.level);
                        for x in b.x0..=b.x1 {
                            let i = row + x as usize;
                            if s.reached(i) {
                                put(&mut field, i, x, z, c);
                            }
                        }
                    }
                }
            } else {
                for &i in &s.settled {
                    let tile = dims.tile(i as usize);
                    let c = dims.chunk_of(tile.x, tile.z, tile.level);
                    put(&mut field, i as usize, tile.x, tile.z, c);
                }
            }
        });
        field
    }

    /// The storage slot of map chunk `c`, allocated on first use.
    fn slot(&mut self, c: usize) -> usize {
        if self.slots[c] == NO_SLOT {
            self.slots[c] = (self.dist.len() / CHUNK_AREA) as u32;
            self.dist.extend(std::iter::repeat_n(u32::MAX, CHUNK_AREA));
            self.step.extend(std::iter::repeat_n(UNREACHED, CHUNK_AREA));
        }
        self.slots[c] as usize
    }

    fn at(&self, tile: TilePos) -> Option<usize> {
        if !self.dims.contains(tile) {
            return None;
        }
        let slot = self.slots[self.dims.chunk_of(tile.x, tile.z, tile.level)];
        (slot != NO_SLOT).then(|| slot as usize * CHUNK_AREA + local_xz(tile.x, tile.z))
    }

    /// The first goal the field was asked for.
    pub fn goal(&self) -> TilePos {
        self.goals[0]
    }

    pub fn goals(&self) -> &[TilePos] {
        &self.goals
    }

    /// The map revision the field is known to be valid at: the one it was
    /// computed or repaired at, or a later one whose changes do not touch
    /// it. When it differs from [`NavGrid::revision`], steps may run into
    /// new walls; check [`FlowField::is_current`] or fetch it again.
    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Relaxed)
    }

    /// Whether every distance and step in the field holds on the map as it
    /// is now. True at the revision it was computed at, and after later
    /// changes that touch none of the tiles it reaches nor its goals.
    pub fn is_current(&self, nav: &NavGrid) -> bool {
        let revision = self.revision();
        if revision == nav.revision() {
            return true;
        }
        if self.dims != nav.dims {
            return false;
        }
        let Some(mut changed) = nav.log.since(revision) else {
            return false;
        };
        if changed.any(|i| self.touches(i as usize)) {
            return false;
        }
        self.revision.store(nav.revision(), Ordering::Relaxed);
        true
    }

    /// Whether a change to tile `i` could change the field: it reaches the
    /// tile, or the tile is a goal.
    fn touches(&self, i: usize) -> bool {
        self.index_at(i)
            .is_some_and(|at| self.step[at] != UNREACHED)
            || self
                .goals
                .iter()
                .any(|&g| self.dims.try_index(g) == Some(i))
    }

    /// Storage position of map tile index `i`, if its chunk has a slot.
    fn index_at(&self, i: usize) -> Option<usize> {
        if i >= self.dims.tile_count() {
            return None;
        }
        let tile = self.dims.tile(i);
        self.at_xz(tile.x, tile.z, tile.level)
    }

    /// Storage position of an inside tile, if its chunk has a slot.
    #[inline]
    fn at_xz(&self, x: i32, z: i32, level: u8) -> Option<usize> {
        let slot = self.slots[self.dims.chunk_of(x, z, level)];
        (slot != NO_SLOT).then(|| slot as usize * CHUNK_AREA + local_xz(x, z))
    }

    /// The distance stored for an inside tile, [`FAR`] if unreached.
    #[inline]
    fn dist_xz(&self, x: i32, z: i32, level: u8) -> u32 {
        self.at_xz(x, z, level)
            .filter(|&at| self.step[at] != UNREACHED)
            .map_or(FAR, |at| self.dist[at])
    }

    /// Sets an inside tile to `dist`, heading for `next`, or a goal if `None`.
    fn set_xz(&mut self, x: i32, z: i32, level: u8, dist: u32, next: Option<TilePos>) {
        let at = self.slot(self.dims.chunk_of(x, z, level)) * CHUNK_AREA + local_xz(x, z);
        if self.step[at] == UNREACHED {
            self.reached += 1;
        }
        let i = self.dims.index_xz(x, z, level) as u32;
        let step = match next {
            None => AT_GOAL,
            Some(to) => match (to.level == level)
                .then(|| dir_of(to.x - x, to.z - z))
                .flatten()
            {
                Some(dir) => dir as u8,
                None => {
                    self.link_next.insert(i, to);
                    VIA_LINK
                }
            },
        };
        if step != VIA_LINK && !self.link_next.is_empty() {
            self.link_next.remove(&i);
        }
        self.dist[at] = dist;
        self.step[at] = step;
    }

    /// Clears tile `i`, stored at `at`.
    fn unreach(&mut self, i: usize, at: usize) {
        if self.step[at] != UNREACHED {
            self.reached -= 1;
        }
        if self.step[at] == VIA_LINK {
            self.link_next.remove(&(i as u32));
        }
        self.step[at] = UNREACHED;
        self.dist[at] = FAR;
    }

    /// Whether the stored step out of tile `i` still holds: the step is
    /// still allowed and still costs the same.
    fn step_holds(&self, nav: &NavGrid, i: usize, at: usize) -> bool {
        if !nav.walkable_index(i) {
            return false;
        }
        match self.step[at] {
            AT_GOAL => true,
            VIA_LINK => {
                let Some(&next) = self.link_next.get(&(i as u32)) else {
                    return false;
                };
                let j = self.dims.index(next);
                let paid = self.dist[at].wrapping_sub(self.dist_xz(next.x, next.z, next.level));
                nav.walkable_index(j)
                    && nav
                        .links
                        .at(i)
                        .iter()
                        .any(|&(other, cost)| other as usize == j && cost == paid)
            }
            dir => nav.masks[i] & (1 << dir) != 0,
        }
    }

    /// Brings the field up to date with the map by repairing what changed.
    /// Returns false, leaving the field unusable, when that is not possible
    /// or not worth it; compute it again then.
    pub(crate) fn repair(&mut self, nav: &NavGrid) -> bool {
        let now = nav.revision();
        let from = self.revision();
        if from == now {
            return true;
        }
        if self.dims != nav.dims {
            return false;
        }
        let Some(count) = nav.log.count_since(from) else {
            return false;
        };
        if count > (self.reached / 8).max(4 * CHUNK_AREA) {
            return false;
        }
        let mut changed: Vec<u32> = nav.log.since(from).into_iter().flatten().collect();
        changed.sort_unstable();
        changed.dedup();
        if !changed.iter().any(|&i| self.touches(i as usize)) {
            self.revision.store(now, Ordering::Relaxed);
            return true;
        }
        let dims = self.dims;
        // Past this many tiles cleared or settled, refilling costs about as
        // much as computing afresh.
        let budget = self.reached / 8 + 4 * CHUNK_AREA;
        let changed: Vec<TilePos> = changed.into_iter().map(|i| dims.tile(i as usize)).collect();

        // 1. Changed tiles whose own step no longer holds.
        let mut stack: Vec<TilePos> = changed
            .iter()
            .copied()
            .filter(|t| {
                let i = dims.index(*t);
                self.at_xz(t.x, t.z, t.level)
                    .is_some_and(|at| self.step[at] != UNREACHED && !self.step_holds(nav, i, at))
            })
            .collect();
        // 2. Everything whose route ran through them.
        let mut cleared: Vec<TilePos> = Vec::new();
        for &t in &stack {
            let at = self.at_xz(t.x, t.z, t.level).unwrap();
            self.unreach(dims.index(t), at);
            cleared.push(t);
        }
        while let Some(u) = stack.pop() {
            for (dir, &(dx, dz)) in DIRS.iter().enumerate() {
                let (nx, nz) = (u.x + dx, u.z + dz);
                if !dims.contains_xz(nx, nz) {
                    continue;
                }
                let Some(at) = self.at_xz(nx, nz, u.level) else {
                    continue;
                };
                // The neighbour stepped to `u` if its step is the opposite of `dir`.
                if self.step[at] as usize == opposite(dir) {
                    let n = TilePos::new(nx, nz, u.level);
                    self.unreach(dims.index(n), at);
                    cleared.push(n);
                    stack.push(n);
                }
            }
            let ui = dims.index(u);
            if nav.flags[ui] & LINKED != 0 {
                for &(n, _) in nav.links.at(ui) {
                    let n = dims.tile(n as usize);
                    let Some(at) = self.at_xz(n.x, n.z, n.level) else {
                        continue;
                    };
                    let ni = dims.index(n) as u32;
                    if self.step[at] == VIA_LINK && self.link_next.get(&ni) == Some(&u) {
                        self.unreach(ni as usize, at);
                        cleared.push(n);
                        stack.push(n);
                    }
                }
            }
            if cleared.len() > budget {
                return false;
            }
        }

        // 3. Seeds: goals that can be stood on again, cleared and changed
        // tiles from their best neighbour, and changed tiles that still
        // hold, which may now lead somewhere more cheaply.
        let mut seeds: Vec<(u32, TilePos)> = Vec::new();
        for goal in self.goals.clone() {
            if let Some(g) = dims.try_index(goal)
                && nav.walkable_index(g)
                && self.dist_xz(goal.x, goal.z, goal.level) != 0
            {
                self.set_xz(goal.x, goal.z, goal.level, 0, None);
                seeds.push((0, goal));
            }
        }
        cleared.extend(changed);
        for u in cleared {
            let ui = dims.index(u);
            if !nav.walkable_index(ui) {
                continue;
            }
            let held = self.dist_xz(u.x, u.z, u.level);
            if held != FAR {
                seeds.push((held, u));
                continue;
            }
            let mut best: Option<(u32, TilePos)> = None;
            let mut bits = nav.masks[ui];
            while bits != 0 {
                let dir = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                let v = u.offset(DIRS[dir].0, DIRS[dir].1);
                let d = self.dist_xz(v.x, v.z, v.level);
                if d != FAR && best.is_none_or(|(b, _)| d + DIR_COSTS[dir] < b) {
                    best = Some((d + DIR_COSTS[dir], v));
                }
            }
            if nav.flags[ui] & LINKED != 0 {
                for &(v, cost) in nav.links.at(ui) {
                    let v = dims.tile(v as usize);
                    let d = self.dist_xz(v.x, v.z, v.level);
                    if nav.walkable_index(dims.index(v))
                        && d != FAR
                        && best.is_none_or(|(b, _)| d + cost < b)
                    {
                        best = Some((d + cost, v));
                    }
                }
            }
            if let Some((d, v)) = best {
                self.set_xz(u.x, u.z, u.level, d, Some(v));
                seeds.push((d, u));
            }
        }
        seeds.sort_unstable_by_key(|&(d, _)| d);

        // 4. Dijkstra outwards from the seeds while distances fall. Seeds
        // come in order from the sorted list; everything they reach lies
        // less than the largest step ahead, so a ring of buckets holds it.
        let ring = (crate::DIAGONAL_COST.max(nav.links.max_cost) as usize + 1).next_power_of_two();
        let wrap = ring - 1;
        let mut buckets: Vec<Vec<TilePos>> = vec![Vec::new(); ring];
        let mut pending = 0usize;
        let mut next_seed = 0usize;
        let mut settled = 0usize;
        let Some(&(mut current, _)) = seeds.first() else {
            self.revision.store(now, Ordering::Relaxed);
            return true;
        };
        loop {
            let mut batch = std::mem::take(&mut buckets[current as usize & wrap]);
            pending -= batch.len();
            while next_seed < seeds.len() && seeds[next_seed].0 == current {
                batch.push(seeds[next_seed].1);
                next_seed += 1;
            }
            for &u in &batch {
                if self.dist_xz(u.x, u.z, u.level) != current {
                    continue; // Lowered since it was queued.
                }
                settled += 1;
                let ui = dims.index(u);
                let mut bits = nav.masks[ui];
                while bits != 0 {
                    let dir = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    let (wx, wz) = (u.x + DIRS[dir].0, u.z + DIRS[dir].1);
                    let nd = current + DIR_COSTS[dir];
                    if nd < self.dist_xz(wx, wz, u.level) {
                        self.set_xz(wx, wz, u.level, nd, Some(u));
                        buckets[nd as usize & wrap].push(TilePos::new(wx, wz, u.level));
                        pending += 1;
                    }
                }
                if nav.flags[ui] & LINKED != 0 {
                    for &(w, cost) in nav.links.at(ui) {
                        let w = dims.tile(w as usize);
                        let nd = current + cost;
                        if nav.walkable_index(dims.index(w)) && nd < self.dist_xz(w.x, w.z, w.level)
                        {
                            self.set_xz(w.x, w.z, w.level, nd, Some(u));
                            buckets[nd as usize & wrap].push(w);
                            pending += 1;
                        }
                    }
                }
            }
            batch.clear();
            buckets[current as usize & wrap] = batch;
            if settled > 2 * budget {
                return false;
            }
            if pending > 0 {
                current += 1;
            } else if let Some(&(d, _)) = seeds.get(next_seed) {
                current = d;
            } else {
                break;
            }
        }
        self.revision.store(now, Ordering::Relaxed);
        true
    }

    /// Number of tiles that can reach the goal.
    pub fn len(&self) -> usize {
        self.reached
    }

    pub fn is_empty(&self) -> bool {
        self.reached == 0
    }

    /// The next tile to step to from `tile`. `None` at the goal and where
    /// the goal cannot be reached.
    pub fn next(&self, tile: TilePos) -> Option<TilePos> {
        let at = self.at(tile)?;
        match self.step[at] {
            AT_GOAL | UNREACHED => None,
            VIA_LINK => {
                let i = self.dims.index(tile) as u32;
                self.link_next.get(&i).copied()
            }
            dir => {
                let (dx, dz) = DIRS[dir as usize];
                Some(tile.offset(dx, dz))
            }
        }
    }

    /// Remaining cost to the goal from `tile`, in the units of
    /// [`crate::STEP_COST`]. `Some(0)` on a goal, `None` where unreachable.
    pub fn distance(&self, tile: TilePos) -> Option<u32> {
        let at = self.at(tile)?;
        (self.step[at] != UNREACHED).then_some(self.dist[at])
    }

    /// Whether the goal can be reached from `tile`.
    pub fn reaches(&self, tile: TilePos) -> bool {
        self.distance(tile).is_some()
    }

    /// The whole route from `tile` to the goal, following the field.
    pub fn path_from(&self, tile: TilePos) -> Option<NavPath> {
        self.distance(tile)?;
        let mut tiles = vec![tile];
        let mut at = tile;
        while let Some(next) = self.next(at) {
            tiles.push(next);
            at = next;
            if tiles.len() > self.reached {
                // Cannot happen with a well-formed field; guards against a loop.
                return None;
            }
        }
        Some(NavPath { tiles })
    }
}

/// Index inside a chunk of a tile with non-negative coordinates.
#[inline]
fn local_xz(x: i32, z: i32) -> usize {
    ((z % CHUNK_SIZE) * CHUNK_SIZE + x % CHUNK_SIZE) as usize
}

/// How many fields [`FlowFields`] keeps by default.
pub const DEFAULT_FLOW_FIELD_CAPACITY: usize = 32;

struct Cached {
    field: Arc<FlowField>,
    last_used: u64,
}

/// Cache of shared flow fields, keyed by goal. Fields are computed on first
/// request and shared by every caller. When the map changes, a field the
/// change does not touch stays as it is, and one it does is repaired on its
/// next request (see the module docs). The plugin drops fields that can no
/// longer be repaired, so memory is not held for goals nobody asks for any
/// more. The least recently used field is dropped when the cache is full.
#[derive(Resource)]
pub struct FlowFields {
    cache: HashMap<Vec<TilePos>, Cached>,
    capacity: usize,
    clock: u64,
    computed: u64,
    repaired: u64,
}

impl Default for FlowFields {
    fn default() -> Self {
        Self::with_capacity(DEFAULT_FLOW_FIELD_CAPACITY)
    }
}

impl FlowFields {
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            cache: HashMap::new(),
            capacity: capacity.max(1),
            clock: 0,
            computed: 0,
            repaired: 0,
        }
    }

    /// The field towards `goal`, computed now if missing or stale.
    pub fn get(&mut self, nav: &NavGrid, goal: TilePos) -> Arc<FlowField> {
        self.get_key(nav, &[goal])
    }

    /// The field towards the nearest of `goals`, for example any free
    /// toilet. Cached by the set of goals, in any order.
    pub fn get_any(&mut self, nav: &NavGrid, goals: &[TilePos]) -> Arc<FlowField> {
        let mut key = goals.to_vec();
        key.sort_unstable();
        key.dedup();
        self.get_key(nav, &key)
    }

    fn get_key(&mut self, nav: &NavGrid, key: &[TilePos]) -> Arc<FlowField> {
        self.clock += 1;
        let now = self.clock;
        if let Some(cached) = self.cache.get_mut(key) {
            if cached.field.is_current(nav) {
                cached.last_used = now;
                return cached.field.clone();
            }
            // Repair in place if nobody else holds it, otherwise a copy, so
            // callers holding the old field keep a consistent one.
            let repaired = match Arc::get_mut(&mut cached.field) {
                Some(field) => field.repair(nav),
                None => {
                    let mut copy = FlowField::clone(&cached.field);
                    let ok = copy.repair(nav);
                    if ok {
                        cached.field = Arc::new(copy);
                    }
                    ok
                }
            };
            if repaired {
                self.repaired += 1;
                cached.last_used = now;
                return cached.field.clone();
            }
        }
        let field = Arc::new(FlowField::compute(nav, key));
        self.computed += 1;
        if !self.cache.contains_key(key) && self.cache.len() >= self.capacity {
            self.evict_one();
        }
        self.cache.insert(
            key.to_vec(),
            Cached {
                field: field.clone(),
                last_used: now,
            },
        );
        field
    }

    /// The cached field towards `goal` if it is current, without computing.
    pub fn cached(&self, nav: &NavGrid, goal: TilePos) -> Option<Arc<FlowField>> {
        self.cache
            .get(&[goal][..])
            .filter(|cached| cached.field.is_current(nav))
            .map(|cached| cached.field.clone())
    }

    /// Drops every field that does not hold on the map as it is now (see
    /// [`FlowField::is_current`]), repairable or not.
    pub fn prune(&mut self, nav: &NavGrid) {
        self.cache.retain(|_, cached| cached.field.is_current(nav));
    }

    /// Drops the fields that could only be computed again, not repaired:
    /// the map's change log no longer reaches back to them.
    pub fn prune_unrepairable(&mut self, nav: &NavGrid) {
        self.cache.retain(|_, cached| {
            cached.field.dims == nav.dims && nav.log.count_since(cached.field.revision()).is_some()
        });
    }

    fn evict_one(&mut self) {
        if let Some(oldest) = self
            .cache
            .iter()
            .min_by_key(|(_, cached)| cached.last_used)
            .map(|(key, _)| key.clone())
        {
            self.cache.remove(&oldest);
        }
    }

    pub fn len(&self) -> usize {
        self.cache.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cache.is_empty()
    }

    pub fn clear(&mut self) {
        self.cache.clear();
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn set_capacity(&mut self, capacity: usize) {
        self.capacity = capacity.max(1);
        while self.cache.len() > self.capacity {
            self.evict_one();
        }
    }

    /// How many fields have been computed from scratch so far, for
    /// statistics and tests.
    pub fn computed(&self) -> u64 {
        self.computed
    }

    /// How many fields have been repaired after a change instead of being
    /// computed again.
    pub fn repaired(&self) -> u64 {
        self.repaired
    }
}
