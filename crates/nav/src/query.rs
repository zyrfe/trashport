//! The public queries on [`NavGrid`].

use protocol::coords::{Edge, EdgeAxis, TilePos};

use crate::map::{Connectivity, DIR_COSTS, DIRS, DOOR_N, DOOR_W, LINKED, dir_of};
use crate::search::{Goals, astar};
use crate::{NavGrid, NavPath};

impl NavGrid {
    /// Bumps whenever walkability changes anywhere. Agents compare it to
    /// decide whether to replan.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Bumps only when what can reach what changes: two tiles that could
    /// reach each other no longer can (a split), two that could not now can
    /// (a join), or which tiles reach outdoors changed (a landing pad came or
    /// went, or the site's edge was blocked or cleared). A wall built in open
    /// floor, or a doorway swapped for a wall beside another way round,
    /// changes [`NavGrid::revision`] but not this.
    ///
    /// Tiles that become walkable or unwalkable count only through what they
    /// do to the others: covering a tile in open ground is not a split. A
    /// verdict about a particular tile still needs that tile checked.
    ///
    /// Crates that keep reachability verdicts (parked jobs, rooms that
    /// cannot be reached) re-check them when this changes;
    /// [`NavGrid::connectivity`] says which kind of change it was, and the
    /// plugin sends [`crate::RegionsChanged`] for each.
    pub fn regions_revision(&self) -> u64 {
        self.connectivity.any
    }

    /// The counters behind [`NavGrid::regions_revision`], one per kind of
    /// change. A rebuild bumps them all.
    pub fn connectivity(&self) -> Connectivity {
        self.connectivity
    }

    /// Whether walkers arriving at the port can get to `tile`: it is
    /// walkable and joined, by grid steps and stairs, to a walkable tile on
    /// the ground at the site's edge or on a landing pad. Constant time.
    pub fn reaches_outdoors(&self, tile: TilePos) -> bool {
        self.dims
            .try_index(tile)
            .and_then(|i| self.component_of(i))
            .is_some_and(|c| self.outdoor.get(c as usize).copied().unwrap_or(false))
    }

    /// Whether a doorway stands on `edge`: a wall type walkers step through.
    /// Its posts block diagonal steps past its ends.
    pub fn is_doorway(&self, edge: Edge) -> bool {
        let tile = edge.owner_tile();
        let bit = match edge.axis {
            EdgeAxis::X => DOOR_N,
            EdgeAxis::Z => DOOR_W,
        };
        self.dims
            .try_index(tile)
            .is_some_and(|i| self.doors[i] & bit != 0)
    }

    pub fn is_walkable(&self, tile: TilePos) -> bool {
        self.dims
            .try_index(tile)
            .is_some_and(|i| self.walkable_index(i))
    }

    /// `to` must be one of the 8 neighbours of `from` on the same level.
    ///
    /// Also true when `from` and `to` are the two ends of a link whose ends
    /// are both walkable: how routes cross between levels by stairs.
    pub fn can_step(&self, from: TilePos, to: TilePos) -> bool {
        let Some(i) = self.dims.try_index(from) else {
            return false;
        };
        if from.level == to.level
            && let Some(dir) = dir_of(to.x - from.x, to.z - from.z)
        {
            return self.masks[i] & (1 << dir) != 0;
        }
        self.link_cost(i, to).is_some()
    }

    /// The tiles one legal step away from `tile`, links included.
    pub fn steps(&self, tile: TilePos) -> impl Iterator<Item = TilePos> + '_ {
        let index = self.dims.try_index(tile);
        let mask = index.map_or(0, |i| self.masks[i]);
        let grid_steps = (0..8)
            .filter(move |dir| mask & (1 << dir) != 0)
            .map(move |dir| tile.offset(DIRS[dir].0, DIRS[dir].1));
        let links = index
            .filter(|&i| self.flags[i] & LINKED != 0)
            .map(|i| self.links.at(i))
            .unwrap_or(&[]);
        let link_steps = links
            .iter()
            .filter(|(j, _)| self.walkable_index(*j as usize))
            .map(|(j, _)| self.dims.tile(*j as usize));
        grid_steps.chain(link_steps)
    }

    fn link_cost(&self, from: usize, to: TilePos) -> Option<u32> {
        if self.flags[from] & LINKED == 0 {
            return None;
        }
        let j = self.dims.try_index(to)? as u32;
        self.links
            .at(from)
            .iter()
            .find(|(other, _)| *other == j)
            .filter(|_| self.walkable_index(j as usize))
            .map(|(_, cost)| *cost)
    }

    /// The cost of one legal step, in the units of [`crate::STEP_COST`].
    pub fn step_cost(&self, from: TilePos, to: TilePos) -> Option<u32> {
        let i = self.dims.try_index(from)?;
        if from.level == to.level
            && let Some(dir) = dir_of(to.x - from.x, to.z - from.z)
        {
            return (self.masks[i] & (1 << dir) != 0).then_some(DIR_COSTS[dir]);
        }
        self.link_cost(i, to)
    }

    /// The cost of following `path` on the current map, or `None` if any step
    /// is no longer legal. Doubles as a check that a stored path is still good.
    pub fn path_cost(&self, path: &NavPath) -> Option<u32> {
        if !path.tiles.first().is_some_and(|&t| self.is_walkable(t)) {
            return None;
        }
        path.tiles
            .windows(2)
            .map(|pair| self.step_cost(pair[0], pair[1]))
            .sum()
    }

    /// Closest walkable tile to `tile`, itself included, within `max_radius`
    /// tiles (a square around it) on the same level. Closest by straight-line
    /// distance; ties go to the lowest `z`, then the lowest `x`.
    pub fn nearest_walkable(&self, tile: TilePos, max_radius: u32) -> Option<TilePos> {
        if tile.level >= self.dims.levels {
            return None;
        }
        if self.is_walkable(tile) {
            return Some(tile);
        }
        let limit = (max_radius as i64).min((self.dims.w + self.dims.d) as i64 + 1) as i32;
        // Square rings outwards. A ring at radius r holds nothing nearer than
        // r, so stop once r passes the best distance found.
        let mut best: Option<(i64, i32, i32)> = None;
        for r in 1..=limit {
            if best.is_some_and(|(d2, _, _)| (r as i64) * (r as i64) > d2) {
                break;
            }
            for z in (tile.z - r).max(0)..=(tile.z + r).min(self.dims.d - 1) {
                // The top and bottom rows of the ring, or its two sides.
                let (x0, x1, step) = if (z - tile.z).abs() == r {
                    ((tile.x - r).max(0), (tile.x + r).min(self.dims.w - 1), 1)
                } else {
                    (tile.x - r, tile.x + r, 2 * r as usize)
                };
                for x in (x0..=x1).step_by(step) {
                    if self.walk_xz(x, z, tile.level) {
                        let (dx, dz) = ((x - tile.x) as i64, (z - tile.z) as i64);
                        let candidate = (dx * dx + dz * dz, z, x);
                        best = Some(best.map_or(candidate, |b| b.min(candidate)));
                    }
                }
            }
        }
        best.map(|(_, z, x)| TilePos::new(x, z, tile.level))
    }

    /// Cheap test, using connected regions, that a route exists.
    pub fn reachable(&self, from: TilePos, to: TilePos) -> bool {
        let (Some(a), Some(b)) = (self.dims.try_index(from), self.dims.try_index(to)) else {
            return false;
        };
        match (self.component_of(a), self.component_of(b)) {
            (Some(ca), Some(cb)) => ca == cb,
            _ => false,
        }
    }

    /// Shortest route. `tiles` includes both ends; consecutive tiles are
    /// neighbours (or the two ends of a link).
    ///
    /// `None` if either end is not walkable or no route exists; that case is
    /// answered from the region components without searching.
    pub fn find_path(&self, from: TilePos, to: TilePos) -> Option<NavPath> {
        if !self.reachable(from, to) {
            return None;
        }
        if from == to {
            return Some(NavPath { tiles: vec![from] });
        }
        let start = self.dims.index(from);
        let goal = self.dims.index(to);
        let route = astar(self, start, &Goals::one(self, start, goal), None)?;
        Some(self.to_path(&route.tiles))
    }

    /// Route to whichever goal is cheapest to reach. Returns the goal's
    /// index in `goals`. Goals that are not walkable or not reachable are
    /// skipped; if a tile appears twice, the first index is returned.
    pub fn find_path_to_any(&self, from: TilePos, goals: &[TilePos]) -> Option<(usize, NavPath)> {
        let start = self.dims.try_index(from)?;
        let component = self.component_of(start)?;
        let mut usable: Vec<(usize, usize)> = Vec::new();
        for (position, &goal) in goals.iter().enumerate() {
            if goal == from {
                return Some((position, NavPath { tiles: vec![from] }));
            }
            if let Some(i) = self.dims.try_index(goal)
                && self.component_of(i) == Some(component)
            {
                usable.push((i, position));
            }
        }
        match usable.as_slice() {
            [] => None,
            &[(index, position)] => {
                let route = astar(self, start, &Goals::one(self, start, index), None)?;
                Some((position, self.to_path(&route.tiles)))
            }
            many => {
                let route = astar(self, start, &Goals::many(self, start, many), None)?;
                Some((route.goal, self.to_path(&route.tiles)))
            }
        }
    }

    pub(crate) fn to_path(&self, indices: &[u32]) -> NavPath {
        NavPath {
            tiles: indices
                .iter()
                .map(|&i| self.dims.tile(i as usize))
                .collect(),
        }
    }
}
