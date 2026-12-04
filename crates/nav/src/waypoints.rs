//! Turning tile routes into straight-line waypoints.
//!
//! A route on the grid only moves in eight directions, so walking it tile by
//! tile zigzags. [`NavGrid::waypoints`] keeps the tiles where a walker has to
//! turn and drops the ones it can walk past in a straight line.
//!
//! A straight line between two tile centres is accepted only if a walker of
//! radius [`WAYPOINT_CLEARANCE`] moving along it would touch nothing: no tile
//! that is not walkable and no wall, walls counted at their full thickness
//! including the posts at their ends. A doorway counts as its two posts
//! only, so a line may pass through its opening, near the middle. Every
//! single step of a route passes that test (the nearest obstacle is at least
//! 0.4 tiles from a step's line, and a step through a doorway crosses it
//! half a tile from each post), so the result is never worse than the route
//! itself.

use protocol::coords::{TilePos, WALL_THICKNESS};

use crate::map::{DOOR_N, DOOR_W, WALL_N, WALL_W};
use crate::{NavGrid, NavPath};

/// Clearance a straight segment keeps from walls and unwalkable tiles, in
/// tiles. A little more than a walker's radius.
pub const WAYPOINT_CLEARANCE: f32 = 0.3;

impl NavGrid {
    /// Whether a walker can go in a straight line from the centre of `from`
    /// to the centre of `to` on one level, keeping [`WAYPOINT_CLEARANCE`]
    /// from every wall and unwalkable tile.
    pub fn clear_line(&self, from: TilePos, to: TilePos) -> bool {
        if from.level != to.level || !self.is_walkable(from) || !self.is_walkable(to) {
            return false;
        }
        if from == to {
            return true;
        }
        let segment = Segment {
            ax: from.x as f64 + 0.5,
            az: from.z as f64 + 0.5,
            bx: to.x as f64 + 0.5,
            bz: to.z as f64 + 0.5,
        };
        // Anything within the clearance of a point on the line lies in the
        // 3x3 tiles around the tile holding it, or on the edges of those.
        let mut clear = true;
        walk_line(from.x, from.z, to.x, to.z, |x, z| {
            clear = self.clear_around(&segment, x, z, from.level);
            clear
        });
        clear
    }

    /// Clearance for a detour between exact floor positions, including the
    /// posts in an open doorway. Both endpoints are on the given level.
    pub fn clear_floor_segment(
        &self,
        from: bevy::math::Vec3,
        to: bevy::math::Vec3,
        level: u8,
    ) -> bool {
        let start = TilePos::from_world(from, level);
        let end = TilePos::from_world(to, level);
        if !self.is_walkable(start) || !self.is_walkable(end) {
            return false;
        }
        let segment = Segment {
            ax: from.x.into(),
            az: from.z.into(),
            bx: to.x.into(),
            bz: to.z.into(),
        };
        // Samples at most one tile apart cover the segment with overlapping
        // 3x3 neighborhoods. Each obstacle is tested against the exact segment.
        let delta = to - from;
        let steps = delta.x.abs().max(delta.z.abs()).ceil().max(1.0) as usize;
        (0..=steps).all(|i| {
            let tile = TilePos::from_world(from.lerp(to, i as f32 / steps as f32), level);
            self.clear_around(&segment, tile.x, tile.z, level)
        })
    }

    fn clear_around(&self, seg: &Segment, x: i32, z: i32, level: u8) -> bool {
        let r = WAYPOINT_CLEARANCE as f64;
        let t = WALL_THICKNESS as f64 / 2.0;
        for uz in z - 1..=z + 1 {
            for ux in x - 1..=x + 1 {
                if !self.walk_xz(ux, uz, level) {
                    let (fx, fz) = (ux as f64, uz as f64);
                    if seg.hits(fx - r, fz - r, fx + 1.0 + r, fz + 1.0 + r) {
                        return false;
                    }
                }
            }
        }
        // North and west edges of these tiles cover every edge of the 3x3.
        for uz in z - 1..=z + 2 {
            for ux in x - 1..=x + 2 {
                if !self.dims.contains_xz(ux, uz) {
                    continue;
                }
                let i = self.dims.index_xz(ux, uz, level);
                let f = self.flags[i];
                let d = self.doors[i];
                if f & (WALL_N | WALL_W) == 0 && d == 0 {
                    continue;
                }
                let (fx, fz) = (ux as f64, uz as f64);
                let m = t + r;
                if f & WALL_N != 0 && seg.hits(fx - m, fz - m, fx + 1.0 + m, fz + m) {
                    return false;
                }
                if f & WALL_W != 0 && seg.hits(fx - m, fz - m, fx + m, fz + 1.0 + m) {
                    return false;
                }
                // A doorway is open between its posts, one at each end.
                let post = |vx: f64, vz: f64| seg.hits(vx - m, vz - m, vx + m, vz + m);
                if d & DOOR_N != 0 && (post(fx, fz) || post(fx + 1.0, fz)) {
                    return false;
                }
                if d & DOOR_W != 0 && (post(fx, fz) || post(fx, fz + 1.0)) {
                    return false;
                }
            }
        }
        true
    }

    /// Turns a route into the tiles a walker should head for in straight
    /// lines: the first tile, every tile where it must change direction, and
    /// the last tile. Never produces a segment that crosses a wall or an
    /// unwalkable tile (see [`NavGrid::clear_line`]).
    ///
    /// Both ends of every link step (stairs) are kept, one after the other,
    /// and no straight segment skips a link: the route is straightened
    /// separately on each side. A walker reaching the first end crosses the
    /// link as [`NavGrid::link_step`] describes, then carries on.
    pub fn waypoints(&self, path: &NavPath) -> Vec<TilePos> {
        let tiles = &path.tiles;
        if tiles.len() <= 2 {
            return tiles.clone();
        }
        let mut out: Vec<TilePos> = Vec::new();
        let mut begin = 0;
        for i in 0..tiles.len() - 1 {
            if is_link_step(tiles[i], tiles[i + 1]) {
                self.straighten(&tiles[begin..=i], &mut out);
                begin = i + 1;
            }
        }
        self.straighten(&tiles[begin..], &mut out);
        out
    }

    /// Appends the waypoints of a run of grid steps on one level, both ends
    /// included.
    fn straighten(&self, tiles: &[TilePos], out: &mut Vec<TilePos>) {
        let n = tiles.len();
        if n <= 2 {
            out.extend_from_slice(tiles);
            return;
        }
        // Candidates: tiles where the route turns, and the end.
        let step = |i: usize| {
            let (a, b) = (tiles[i], tiles[i + 1]);
            (b.x - a.x, b.z - a.z)
        };
        let mut candidates: Vec<usize> = (1..n - 1).filter(|&i| step(i - 1) != step(i)).collect();
        candidates.push(n - 1);

        out.push(tiles[0]);
        let mut anchor = 0usize;
        let mut last_ok: Option<usize> = None;
        let mut k = 0;
        while k < candidates.len() {
            let c = candidates[k];
            if self.clear_line(tiles[anchor], tiles[c]) {
                last_ok = Some(c);
                k += 1;
                continue;
            }
            match last_ok.take() {
                Some(p) => {
                    out.push(tiles[p]);
                    anchor = p;
                }
                None => {
                    // The straight run from the anchor to the next candidate
                    // is the route itself: always safe.
                    out.push(tiles[c]);
                    anchor = c;
                    k += 1;
                }
            }
        }
        if anchor != n - 1 {
            out.push(tiles[n - 1]);
        }
    }
}

/// Whether a route step between consecutive tiles crosses a link rather
/// than going to a grid neighbour.
fn is_link_step(a: TilePos, b: TilePos) -> bool {
    a.level != b.level || (b.x - a.x).abs() > 1 || (b.z - a.z).abs() > 1
}

/// A segment between two points on the floor, in tiles.
struct Segment {
    ax: f64,
    az: f64,
    bx: f64,
    bz: f64,
}

impl Segment {
    /// Whether the segment touches the rectangle `[x0, x1] x [z0, z1]`.
    fn hits(&self, x0: f64, z0: f64, x1: f64, z1: f64) -> bool {
        let mut t0: f64 = 0.0;
        let mut t1: f64 = 1.0;
        for (p, dp, lo, hi) in [
            (self.ax, self.bx - self.ax, x0, x1),
            (self.az, self.bz - self.az, z0, z1),
        ] {
            if dp.abs() < 1e-12 {
                if p < lo || p > hi {
                    return false;
                }
            } else {
                let (mut ta, mut tb) = ((lo - p) / dp, (hi - p) / dp);
                if ta > tb {
                    std::mem::swap(&mut ta, &mut tb);
                }
                t0 = t0.max(ta);
                t1 = t1.min(tb);
                if t0 > t1 {
                    return false;
                }
            }
        }
        true
    }
}

/// Visits the tiles a line between two tile centres passes through, in
/// order. Where the line passes exactly through a grid corner it steps
/// diagonally. Stops early when `visit` returns false.
fn walk_line(x0: i32, z0: i32, x1: i32, z1: i32, mut visit: impl FnMut(i32, i32) -> bool) {
    let (dx, dz) = (x1 - x0, z1 - z0);
    let (nx, nz) = (dx.abs() as i64, dz.abs() as i64);
    let (sx, sz) = (dx.signum(), dz.signum());
    let (mut x, mut z) = (x0, z0);
    let (mut ix, mut iz) = (0i64, 0i64);
    if !visit(x, z) {
        return;
    }
    while ix < nx || iz < nz {
        let decision = (1 + 2 * ix) * nz - (1 + 2 * iz) * nx;
        if decision == 0 {
            x += sx;
            z += sz;
            ix += 1;
            iz += 1;
        } else if decision < 0 {
            x += sx;
            ix += 1;
        } else {
            z += sz;
            iz += 1;
        }
        if !visit(x, z) {
            return;
        }
    }
}
