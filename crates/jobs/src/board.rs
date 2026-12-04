//! The board itself: storage, the claim search and the state changes.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use bevy::prelude::*;
use nav::NavGrid;
use protocol::coords::{Edge, Level, TilePos};
use protocol::jobs::{JobFinished, JobId, JobKind, JobKindSummary, JobSpec, JobState, StaffRole};

use crate::tuning;

/// One job on the board.
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub spec: JobSpec,
    pub state: JobState,
    /// Game tick it was posted.
    pub posted: u64,
    /// Who has it, while claimed.
    pub worker: Option<Entity>,
    /// Ticks of work done so far. Kept if the worker lets it go.
    pub progress: u32,
    /// Open, but no worker of its role can reach it. Retried when the map
    /// or the set of workers changes.
    pub parked: bool,
    /// A worker who could not get there, and the map revision it tried on.
    /// Not offered to them again until the map changes.
    shunned: Option<(Entity, u64)>,
    /// `priority * AGE_STEP - posted`. Effective priority at `now` is
    /// `floor((key + now) / AGE_STEP)`, so ordering by key orders by
    /// effective priority at every tick at once.
    key: i64,
}

impl Job {
    /// Priority plus one for every [`tuning::AGE_STEP_TICKS`] waited.
    pub fn effective_priority(&self, now: u64) -> u64 {
        self.spec.priority as u64 + now.saturating_sub(self.posted) / tuning::AGE_STEP_TICKS
    }

    /// Ticks of work still to do.
    pub fn remaining(&self) -> u32 {
        self.spec.work.saturating_sub(self.progress)
    }
}

/// What a successful [`JobBoard::claim`] hands the worker.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Claim {
    pub id: JobId,
    pub spec: JobSpec,
    /// The reachable tile to stand on. A doorway can be worked from either side.
    pub stand: TilePos,
}

/// How a tick of work went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    /// More to do.
    Progress { done: u32, total: u32 },
    /// Done. [`JobFinished`] goes out at the end of the tick.
    Finished,
    /// The job is not this worker's any more: cancelled, released or gone.
    Lost,
}

type Cell = (i32, i32, Level);
type Entry = (i64, JobId);

fn cell_of(tile: TilePos) -> Cell {
    (
        tile.x.div_euclid(tuning::CELL_SIZE),
        tile.z.div_euclid(tuning::CELL_SIZE),
        tile.level,
    )
}

/// Octile distance in tiles, plus [`tuning::LEVEL_DISTANCE`] per level.
pub fn job_distance(from: TilePos, to: TilePos) -> f32 {
    octile((to.x - from.x).abs(), (to.z - from.z).abs())
        + (to.level as f32 - from.level as f32).abs() * tuning::LEVEL_DISTANCE
}

fn octile(dx: i32, dz: i32) -> f32 {
    let (lo, hi) = if dx < dz { (dx, dz) } else { (dz, dx) };
    hi as f32 + lo as f32 * (std::f32::consts::SQRT_2 - 1.0)
}

/// The least [`job_distance`] from `from` to any tile of `cell`.
fn cell_bound(cell: Cell, from: TilePos) -> f32 {
    let size = tuning::CELL_SIZE;
    let (x0, z0) = (cell.0 * size, cell.1 * size);
    let gap = |v: i32, lo: i32| (lo - v).max(v - (lo + size - 1)).max(0);
    octile(gap(from.x, x0), gap(from.z, z0))
        + (cell.2 as f32 - from.level as f32).abs() * tuning::LEVEL_DISTANCE
}

/// Where a worker at `from` would stand to work on `tile`: the tile itself if
/// it can be walked, otherwise the nearest of its eight neighbours. Only
/// tiles reachable from `from` count.
pub fn stand_tile(nav: &NavGrid, tile: TilePos, from: TilePos) -> Option<TilePos> {
    if nav.is_walkable(tile) {
        return nav.reachable(from, tile).then_some(tile);
    }
    const AROUND: [(i32, i32); 8] = [
        (0, -1),
        (1, 0),
        (0, 1),
        (-1, 0),
        (1, -1),
        (1, 1),
        (-1, 1),
        (-1, -1),
    ];
    AROUND
        .iter()
        .map(|&(dx, dz)| tile.offset(dx, dz))
        .filter(|&t| nav.is_walkable(t) && nav.reachable(from, t))
        .min_by(|a, b| {
            job_distance(from, *a)
                .total_cmp(&job_distance(from, *b))
                .then(a.cmp(b))
        })
}

/// Open, unparked jobs of one role, by key and by cell.
#[derive(Default, Debug)]
struct RoleIndex {
    by_key: BTreeSet<Entry>,
    cells: HashMap<Cell, BTreeSet<Entry>>,
}

impl RoleIndex {
    fn insert(&mut self, key: i64, id: JobId, tile: TilePos) {
        self.by_key.insert((key, id));
        self.cells
            .entry(cell_of(tile))
            .or_default()
            .insert((key, id));
    }

    fn remove(&mut self, key: i64, id: JobId, tile: TilePos) {
        self.by_key.remove(&(key, id));
        let cell = cell_of(tile);
        if let Some(set) = self.cells.get_mut(&cell) {
            set.remove(&(key, id));
            if set.is_empty() {
                self.cells.remove(&cell);
            }
        }
    }
}

fn band_range(low: i64, high: i64) -> std::ops::RangeInclusive<Entry> {
    (low, JobId(0))..=(high, JobId(u64::MAX))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WallWork {
    edge: Edge,
    opens_passage: bool,
}

/// Units of work posted by world state and claimed by staff. Server only.
///
/// Posters call [`JobBoard::post`] and [`JobBoard::cancel`] and react to
/// [`JobFinished`]. Workers carry a [`crate::Worker`] and call
/// [`JobBoard::claim`], then [`JobBoard::work`] each tick at the spot, or
/// [`JobBoard::release`] / [`JobBoard::give_up`] to hand a job back.
///
/// # Choosing
///
/// A trapped technician first looks for a door they can build to reach the port.
/// Otherwise a claim takes the open job of the worker's role with the highest
/// effective priority (its priority plus one per
/// [`tuning::AGE_STEP_TICKS`] waited), and among those the nearest one the
/// worker can reach. Open jobs are kept sorted by a key that orders them by
/// effective priority at any tick, and bucketed by cell of
/// [`tuning::CELL_SIZE`] tiles, so a claim visits cells nearest first and
/// only the jobs of the best band in each. It never scans every job.
///
/// # Reachability
///
/// Jobs that no worker of their role can reach are parked: left out of
/// claims until the nav map changes or workers come and go. Freshly posted
/// and handed-back jobs are checked once, in [`crate::JobsSystems`].
#[derive(Resource, Default, Debug)]
pub struct JobBoard {
    now: u64,
    next_id: u64,
    build_order: HashMap<JobId, i64>,
    /// Derived from active wall blueprints, including those restored from a save.
    walls: HashMap<JobId, WallWork>,
    /// Every unfinished job.
    jobs: HashMap<JobId, Job>,
    /// Unfinished jobs by kind and tile.
    at: HashMap<(JobKind, TilePos), Vec<JobId>>,
    /// Open, unparked jobs, per role.
    claimable: [RoleIndex; StaffRole::COUNT],
    /// Open jobs, parked ones included, by posting tick, per kind.
    open_by_age: [BTreeSet<(u64, JobId)>; JobKind::COUNT],
    /// Claimed jobs and who has them.
    claimed: BTreeMap<JobId, Entity>,
    /// Claimed and parked jobs, per kind.
    claimed_count: [u32; JobKind::COUNT],
    parked_count: [u32; JobKind::COUNT],
    /// Recently finished or cancelled jobs.
    finished: HashMap<JobId, JobState>,
    finished_order: VecDeque<(u64, JobId)>,
    /// Jobs whose reachability needs checking.
    to_check: Vec<JobId>,
    /// Finished messages to send at the end of the tick.
    pending: Vec<JobFinished>,
    version: u64,
    done: u64,
    /// Reachability checks made, for tests and profiling.
    checks: u64,
    seen_revision: Option<u64>,
    seen_workers: [Vec<Entity>; StaffRole::COUNT],
}

impl JobBoard {
    // -----------------------------------------------------------------------
    // Posting

    /// Puts a job on the board, open. Returns its id.
    pub fn post(&mut self, spec: JobSpec) -> JobId {
        self.next_id += 1;
        let id = JobId(self.next_id);
        let key = spec.priority as i64 * tuning::AGE_STEP_TICKS as i64 - self.now as i64;
        let job = Job {
            spec,
            state: JobState::Open,
            posted: self.now,
            worker: None,
            progress: 0,
            parked: false,
            shunned: None,
            key,
        };
        self.at.entry((spec.kind, spec.tile)).or_default().push(id);
        self.jobs.insert(id, job);
        self.open(id);
        id
    }

    /// A wall can be worked from either side. Opening a passage can also free a trapped worker.
    pub fn register_wall(&mut self, id: JobId, edge: Edge, opens_passage: bool) {
        let wall = WallWork { edge, opens_passage };
        if let Some(job) = self.jobs.get_mut(&id)
            && self.walls.insert(id, wall) != Some(wall)
        {
            job.shunned = None;
            self.to_check.push(id);
            self.version += 1;
        }
    }

    fn work_stand(&self, id: JobId, job: &Job, nav: &NavGrid, from: TilePos) -> Option<TilePos> {
        if let Some(&WallWork { edge, .. }) = self.walls.get(&id) {
            let sides = edge.tiles();
            if edge.level == job.spec.tile.level || sides.iter().any(|&tile| nav.is_walkable(tile)) {
                return sides
                    .into_iter()
                    .filter(|&tile| nav.reachable(from, tile))
                    .min_by(|a, b| job_distance(from, *a).total_cmp(&job_distance(from, *b)));
            }
        }
        // Construction can also work from beneath an unsupported upper edge.
        stand_tile(nav, job.spec.tile, from)
    }

    /// The tile to step onto when this door connects the work site to the port.
    pub fn exit_through(&self, id: JobId, stand: TilePos, nav: &NavGrid) -> Option<TilePos> {
        let wall = self.walls.get(&id)?;
        if !wall.opens_passage {
            return None;
        }
        let [a, b] = wall.edge.tiles();
        let other = if stand == a {
            b
        } else if stand == b {
            a
        } else {
            return None;
        };
        (!nav.reaches_outdoors(stand) && nav.reaches_outdoors(other)).then_some(other)
    }

    fn escape_door(&self, worker: Entity, at: TilePos, nav: &NavGrid) -> Option<(JobId, TilePos)> {
        self.walls
            .iter()
            .filter(|(_, wall)| wall.opens_passage)
            .map(|(id, _)| id)
            .filter_map(|&id| {
                let job = self.jobs.get(&id)?;
                if job.state != JobState::Open
                    || job.parked
                    || job.shunned == Some((worker, nav.revision()))
                {
                    return None;
                }
                let stand = self.work_stand(id, job, nav, at)?;
                self.exit_through(id, stand, nav)?;
                Some((id, stand))
            })
            .min_by(|(id_a, a), (id_b, b)| {
                job_distance(at, *a)
                    .total_cmp(&job_distance(at, *b))
                    .then(id_a.cmp(id_b))
            })
    }

    /// Withdraws a job that is not done yet. A worker on it stops.
    pub fn cancel(&mut self, id: JobId) {
        if self.jobs.contains_key(&id) {
            self.retire(id, JobState::Cancelled, None);
        }
    }

    /// Where a job is in its life. `None` for ids never posted, and for
    /// jobs finished or cancelled more than
    /// [`tuning::FINISHED_MEMORY_TICKS`] ago.
    pub fn state(&self, id: JobId) -> Option<JobState> {
        self.jobs
            .get(&id)
            .map(|job| job.state)
            .or_else(|| self.finished.get(&id).copied())
    }

    /// An unfinished job of this kind at this tile, open or claimed.
    pub fn open_job(&self, kind: JobKind, tile: TilePos) -> Option<JobId> {
        self.at
            .get(&(kind, tile))
            .and_then(|ids| ids.iter().min().copied())
    }

    /// Marks a job done without a worker, as if the work had been finished.
    /// [`JobFinished`] goes out with `worker: None`. Returns whether there
    /// was such a job.
    pub fn complete(&mut self, id: JobId) -> bool {
        if !self.jobs.contains_key(&id) {
            return false;
        }
        self.retire(id, JobState::Done, None);
        true
    }

    // -----------------------------------------------------------------------
    // Reading

    pub fn job(&self, id: JobId) -> Option<&Job> {
        self.jobs.get(&id)
    }

    /// Every unfinished job, in no particular order.
    pub fn jobs(&self) -> impl Iterator<Item = (JobId, &Job)> {
        self.jobs.iter().map(|(id, job)| (*id, job))
    }

    /// Unfinished jobs, open or claimed.
    pub fn len(&self) -> usize {
        self.jobs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.jobs.is_empty()
    }

    /// Open jobs of `role` that workers may claim now (not parked).
    pub fn claimable(&self, role: StaffRole) -> usize {
        self.claimable[role.index()].by_key.len()
    }

    /// Bumps whenever claimable work appears: a post, a hand-back, a job
    /// unparked. Idle workers look again when it moves.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// The tick the board last heard of.
    pub fn now(&self) -> u64 {
        self.now
    }

    /// The counts the UI shows.
    pub fn kind_summary(&self, kind: JobKind) -> JobKindSummary {
        let open = &self.open_by_age[kind.index()];
        JobKindSummary {
            open: open.len() as u32,
            claimed: self.claimed_count[kind.index()],
            unreachable: self.parked_count[kind.index()],
            oldest_since: open.first().map(|(posted, _)| *posted),
        }
    }

    /// Jobs finished since the game started.
    pub fn done(&self) -> u64 {
        self.done
    }

    /// Reachability checks made so far, one per job looked at by
    /// [`JobBoard::refresh_reachability`]. For tests and profiling.
    pub fn checked(&self) -> u64 {
        self.checks
    }

    // -----------------------------------------------------------------------
    // Working

    /// Gives `worker` the best open job for `role` it can reach from `at`
    /// (a walkable tile), and marks it claimed. See the type docs for how
    /// it chooses. `None` if there is nothing it can reach.
    pub fn claim(
        &mut self,
        worker: Entity,
        role: StaffRole,
        at: TilePos,
        nav: &NavGrid,
    ) -> Option<Claim> {
        let escape = if role == StaffRole::Technician && !nav.reaches_outdoors(at) {
            self.escape_door(worker, at, nav)
        } else {
            None
        };
        let (mut id, mut stand) = escape.or_else(|| self.choose(worker, role, at, nav))?;
        if escape.is_none() && self.jobs.get(&id).is_some_and(|j| j.spec.kind == JobKind::Build)
            && !self.build_order.is_empty()
        {
            let baseline = self.build_order.get(&id).copied().unwrap_or_default();
            let mut rank = baseline;
            for (&candidate, job) in &self.jobs {
                let order = self.build_order.get(&candidate).copied().unwrap_or_default();
                if job.spec.kind != JobKind::Build || job.state != JobState::Open
                    || job.parked || order < rank
                    || job.shunned == Some((worker, nav.revision())) { continue; }
                if order == rank {
                    let current = &self.jobs[&id];
                    let priority = job.effective_priority(self.now).cmp(&current.effective_priority(self.now));
                    if priority.is_lt() || (priority.is_eq() &&
                        (job_distance(at, job.spec.tile), candidate) >= (job_distance(at, current.spec.tile), id)) { continue; }
                }
                if let Some(tile) = self.work_stand(candidate, job, nav, at) {
                    id = candidate;
                    stand = tile;
                    rank = order;
                }
            }
        }
        let job = self.jobs.get_mut(&id)?;
        let (key, tile, kind, posted) = (job.key, job.spec.tile, job.spec.kind, job.posted);
        job.state = JobState::Claimed;
        job.worker = Some(worker);
        let spec = job.spec;
        self.claimable[role.index()].remove(key, id, tile);
        self.open_by_age[kind.index()].remove(&(posted, id));
        self.claimed.insert(id, worker);
        self.claimed_count[kind.index()] += 1;
        Some(Claim { id, spec, stand })
    }

    fn choose(
        &self,
        worker: Entity,
        role: StaffRole,
        at: TilePos,
        nav: &NavGrid,
    ) -> Option<(JobId, TilePos)> {
        let index = &self.claimable[role.index()];
        let step = tuning::AGE_STEP_TICKS as i64;
        let now = self.now as i64;
        let mut high = index.by_key.last()?.0;
        for _ in 0..tuning::MAX_BANDS_PER_CLAIM {
            let band = (high + now).div_euclid(step);
            let low = band * step - now;
            if let Some(found) = self.nearest_in_band(index, worker, at, low, high, nav) {
                return Some(found);
            }
            high = index.by_key.range(..(low, JobId(0))).next_back()?.0;
        }
        None
    }

    /// The nearest job with a key in `low..=high` that `worker` can reach.
    fn nearest_in_band(
        &self,
        index: &RoleIndex,
        worker: Entity,
        at: TilePos,
        low: i64,
        high: i64,
        nav: &NavGrid,
    ) -> Option<(JobId, TilePos)> {
        let mut cells: Vec<(f32, Cell, &BTreeSet<Entry>)> = index
            .cells
            .iter()
            .filter(|(_, set)| set.range(band_range(low, high)).next().is_some())
            .map(|(cell, set)| (cell_bound(*cell, at), *cell, set))
            .collect();
        cells.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let revision = nav.revision();
        let mut best: Option<(f32, JobId, TilePos)> = None;
        for (bound, _, set) in cells {
            if best.as_ref().is_some_and(|(d, ..)| bound > *d) {
                break;
            }
            for &(_, id) in set.range(band_range(low, high)) {
                let Some(job) = self.jobs.get(&id) else {
                    continue;
                };
                if job.shunned == Some((worker, revision)) {
                    continue;
                }
                let distance = job_distance(at, job.spec.tile);
                if best
                    .as_ref()
                    .is_some_and(|(d, best_id, _)| (distance, id) >= (*d, *best_id))
                {
                    continue;
                }
                if let Some(stand) = self.work_stand(id, job, nav, at) {
                    best = Some((distance, id, stand));
                }
            }
        }
        best.map(|(_, id, stand)| (id, stand))
    }

    /// One or more ticks of work by `worker` on `id`.
    pub fn work(&mut self, id: JobId, worker: Entity, ticks: u32) -> Work {
        let Some(job) = self.jobs.get_mut(&id) else {
            return Work::Lost;
        };
        if job.state != JobState::Claimed || job.worker != Some(worker) {
            return Work::Lost;
        }
        job.progress = job.progress.saturating_add(ticks);
        if job.progress < job.spec.work {
            return Work::Progress {
                done: job.progress,
                total: job.spec.work,
            };
        }
        self.retire(id, JobState::Done, Some(worker));
        Work::Finished
    }

    /// Updates player ordering without interrupting work or losing progress.
    pub fn set_build_order(&mut self, orders: impl IntoIterator<Item = (JobId, i64)>) {
        let orders: HashMap<_, _> = orders.into_iter().filter(|(_, rank)| *rank != 0).collect();
        if self.build_order != orders {
            self.build_order = orders;
            self.version += 1;
        }
    }

    /// Changes the priority of an unfinished job, open or claimed, keeping
    /// its progress, its worker and how long it has waited. A raised open
    /// job is offered to idle workers at once. Returns whether there was
    /// such a job.
    pub fn set_priority(&mut self, id: JobId, priority: u8) -> bool {
        let Some(job) = self.jobs.get_mut(&id) else {
            return false;
        };
        if job.spec.priority == priority {
            return true;
        }
        let old_key = job.key;
        let new_key = priority as i64 * tuning::AGE_STEP_TICKS as i64 - job.posted as i64;
        job.spec.priority = priority;
        job.key = new_key;
        let (state, parked, tile, kind) = (job.state, job.parked, job.spec.tile, job.spec.kind);
        if state == JobState::Open && !parked {
            let index = &mut self.claimable[kind.role().index()];
            index.remove(old_key, id, tile);
            index.insert(new_key, id, tile);
            self.version += 1;
        }
        true
    }

    /// Hands a claimed job back, open, with its progress kept. Does nothing
    /// unless `worker` has it.
    pub fn release(&mut self, id: JobId, worker: Entity) {
        if self.claimed.get(&id) == Some(&worker) {
            self.reopen(id);
        }
    }

    /// If the map cut off a claimed wall's original work tile, offer its other side.
    pub fn give_up_stand(&mut self, claim: Claim, worker: Entity, at: TilePos, nav: &NavGrid) {
        if self.walls.contains_key(&claim.id)
            && self
                .job(claim.id)
                .and_then(|job| self.work_stand(claim.id, job, nav, at))
                .is_some_and(|stand| stand != claim.stand)
        {
            self.release(claim.id, worker);
        } else {
            self.give_up(claim.id, worker, nav);
        }
    }

    /// Hands a claimed job back because `worker` cannot get there. It is
    /// not offered to them again until the map changes.
    pub fn give_up(&mut self, id: JobId, worker: Entity, nav: &NavGrid) {
        if self.claimed.get(&id) == Some(&worker) {
            if let Some(job) = self.jobs.get_mut(&id) {
                job.shunned = Some((worker, nav.revision()));
            }
            self.reopen(id);
        }
    }

    // -----------------------------------------------------------------------
    // Upkeep, run by the plugin's systems

    /// Moves the board's clock on and forgets long-finished jobs.
    pub fn set_now(&mut self, now: u64) {
        self.now = now;
        while let Some(&(at, id)) = self.finished_order.front() {
            let old = now.saturating_sub(at) > tuning::FINISHED_MEMORY_TICKS;
            if !old && self.finished_order.len() <= tuning::FINISHED_MEMORY_MAX {
                break;
            }
            self.finished_order.pop_front();
            self.finished.remove(&id);
        }
    }

    /// Reopens claimed jobs whose worker `still_has` no longer confirms:
    /// the worker is gone, or has moved on to something else.
    pub fn release_lost(&mut self, still_has: impl Fn(Entity, JobId) -> bool) {
        let lost: Vec<JobId> = self
            .claimed
            .iter()
            .filter(|&(&id, &worker)| !still_has(worker, id))
            .map(|(&id, _)| id)
            .collect();
        for id in lost {
            self.reopen(id);
        }
    }

    /// Parks open jobs that none of `workers` (entity, role, walkable tile)
    /// can reach, and unparks those that one now can. Checks jobs posted or
    /// handed back since the last call; all open jobs when the map has
    /// changed; and every open job of a role whose workers came or went. A
    /// role with no workers parks nothing.
    pub fn refresh_reachability(
        &mut self,
        nav: &NavGrid,
        workers: &[(Entity, StaffRole, TilePos)],
    ) {
        let mut ids = std::mem::take(&mut self.to_check);
        if self.seen_revision != Some(nav.revision()) {
            self.seen_revision = Some(nav.revision());
            // A landing can cover a previously reachable job just as a
            // departure can uncover a parked one.
            for open in &self.open_by_age {
                ids.extend(open.iter().map(|(_, id)| *id));
            }
        }
        for role in StaffRole::ALL {
            let mut seen: Vec<Entity> = workers
                .iter()
                .filter(|(_, r, _)| *r == role)
                .map(|(e, ..)| *e)
                .collect();
            seen.sort();
            if seen != self.seen_workers[role.index()] {
                self.seen_workers[role.index()] = seen;
                for kind in JobKind::ALL.into_iter().filter(|k| k.role() == role) {
                    ids.extend(self.open_by_age[kind.index()].iter().map(|(_, id)| *id));
                }
            }
        }
        ids.sort();
        ids.dedup();
        for id in ids {
            let Some(job) = self.jobs.get(&id) else {
                continue;
            };
            if job.state != JobState::Open {
                continue;
            }
            self.checks += 1;
            let role = job.spec.kind.role();
            let mut any = false;
            let mut reachable = false;
            for (_, _, at) in workers.iter().filter(|(_, r, _)| *r == role) {
                any = true;
                if self.work_stand(id, job, nav, *at).is_some() {
                    reachable = true;
                    break;
                }
            }
            let should_park = any && !reachable;
            if should_park != job.parked {
                self.set_parked(id, should_park);
            }
        }
    }

    /// Takes the finished messages gathered this tick.
    pub fn drain_finished(&mut self) -> Vec<JobFinished> {
        std::mem::take(&mut self.pending)
    }

    // -----------------------------------------------------------------------
    // State changes

    /// Makes an unfinished job open and claimable, and queues it for a
    /// reachability check.
    fn open(&mut self, id: JobId) {
        let Some(job) = self.jobs.get_mut(&id) else {
            return;
        };
        job.state = JobState::Open;
        job.worker = None;
        job.parked = false;
        let (key, tile, kind, posted) = (job.key, job.spec.tile, job.spec.kind, job.posted);
        self.claimable[kind.role().index()].insert(key, id, tile);
        self.open_by_age[kind.index()].insert((posted, id));
        self.to_check.push(id);
        self.version += 1;
    }

    fn reopen(&mut self, id: JobId) {
        if self.claimed.remove(&id).is_some() {
            if let Some(job) = self.jobs.get(&id) {
                self.claimed_count[job.spec.kind.index()] -= 1;
            }
            self.open(id);
        }
    }

    fn set_parked(&mut self, id: JobId, parked: bool) {
        let Some(job) = self.jobs.get_mut(&id) else {
            return;
        };
        job.parked = parked;
        let (key, tile, kind) = (job.key, job.spec.tile, job.spec.kind);
        let index = &mut self.claimable[kind.role().index()];
        if parked {
            index.remove(key, id, tile);
            self.parked_count[kind.index()] += 1;
        } else {
            index.insert(key, id, tile);
            self.parked_count[kind.index()] -= 1;
            self.version += 1;
        }
    }

    /// Takes a job off the board for good.
    fn retire(&mut self, id: JobId, state: JobState, worker: Option<Entity>) {
        self.walls.remove(&id);
        let Some(job) = self.jobs.remove(&id) else {
            return;
        };
        let (key, tile, kind) = (job.key, job.spec.tile, job.spec.kind);
        match job.state {
            JobState::Open => {
                self.open_by_age[kind.index()].remove(&(job.posted, id));
                if job.parked {
                    self.parked_count[kind.index()] -= 1;
                } else {
                    self.claimable[kind.role().index()].remove(key, id, tile);
                }
            }
            JobState::Claimed => {
                self.claimed.remove(&id);
                self.claimed_count[kind.index()] -= 1;
            }
            JobState::Done | JobState::Cancelled => {}
        }
        if let Some(ids) = self.at.get_mut(&(kind, tile)) {
            ids.retain(|&other| other != id);
            if ids.is_empty() {
                self.at.remove(&(kind, tile));
            }
        }
        self.finished.insert(id, state);
        self.finished_order.push_back((self.now, id));
        if state == JobState::Done {
            self.done += 1;
            self.pending.push(JobFinished {
                id,
                spec: job.spec,
                worker,
            });
        }
    }
}

// ---------------------------------------------------------------------------
// Saving

/// A job as saved.
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct SavedJob {
    id: JobId,
    spec: JobSpec,
    state: JobState,
    posted: u64,
    #[serde(with = "protocol::save::entity_opt")]
    worker: Option<Entity>,
    progress: u32,
    parked: bool,
    #[serde(default)]
    door: Option<Edge>,
    shunned: Option<(protocol::save::Ent, u64)>,
    key: i64,
}

/// The whole board as saved: every job and the counters, and the board's
/// memory of finished jobs. The claim indexes are rebuilt from the jobs.
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct SavedBoard {
    now: u64,
    next_id: u64,
    jobs: Vec<SavedJob>,
    finished: Vec<(JobId, JobState)>,
    finished_order: Vec<(u64, JobId)>,
    to_check: Vec<JobId>,
    version: u64,
    done: u64,
    checks: u64,
    seen_revision: Option<u64>,
    seen_workers: Vec<Vec<protocol::save::Ent>>,
}

impl JobBoard {
    /// Jobs finished (done or cancelled) at `tick`.
    pub(crate) fn finished_at(&self, tick: u64) -> impl Iterator<Item = JobId> + '_ {
        self.finished_order
            .iter()
            .filter(move |(at, _)| *at == tick)
            .map(|(_, id)| *id)
    }

    pub(crate) fn to_saved(&self) -> SavedBoard {
        let mut jobs: Vec<SavedJob> = self
            .jobs
            .iter()
            .map(|(id, job)| SavedJob {
                id: *id,
                spec: job.spec,
                state: job.state,
                posted: job.posted,
                worker: job.worker,
                progress: job.progress,
                parked: job.parked,
                door: self.walls.get(id).filter(|wall| wall.opens_passage).map(|wall| wall.edge),
                shunned: job.shunned.map(|(e, rev)| (protocol::save::Ent(e), rev)),
                key: job.key,
            })
            .collect();
        jobs.sort_by_key(|job| job.id);
        let mut finished: Vec<(JobId, JobState)> =
            self.finished.iter().map(|(id, state)| (*id, *state)).collect();
        finished.sort_by_key(|(id, _)| *id);
        SavedBoard {
            now: self.now,
            next_id: self.next_id,
            jobs,
            finished,
            finished_order: self.finished_order.iter().copied().collect(),
            to_check: self.to_check.clone(),
            version: self.version,
            done: self.done,
            checks: self.checks,
            seen_revision: self.seen_revision,
            seen_workers: self
                .seen_workers
                .iter()
                .map(|list| list.iter().map(|e| protocol::save::Ent(*e)).collect())
                .collect(),
        }
    }

    /// The board as it was saved. The claim indexes are rebuilt from the
    /// jobs. The first upkeep checks their saved reachability against the map.
    pub(crate) fn from_saved(saved: SavedBoard) -> Self {
        let mut board = JobBoard {
            now: saved.now,
            next_id: saved.next_id,
            version: saved.version,
            done: saved.done,
            checks: saved.checks,
            // Older saves could list work beneath a docked ship as reachable.
            seen_revision: None,
            to_check: saved.to_check,
            finished: saved.finished.into_iter().collect(),
            finished_order: saved.finished_order.into_iter().collect(),
            ..Default::default()
        };
        for (role, list) in saved.seen_workers.into_iter().enumerate() {
            if let Some(slot) = board.seen_workers.get_mut(role) {
                *slot = list.into_iter().map(|e| e.0).collect();
            }
        }
        for saved in saved.jobs {
            let job = Job {
                spec: saved.spec,
                state: saved.state,
                posted: saved.posted,
                worker: saved.worker,
                progress: saved.progress,
                parked: saved.parked,
                shunned: saved.shunned.map(|(e, rev)| (e.0, rev)),
                key: saved.key,
            };
            let id = saved.id;
            if let Some(edge) = saved.door {
                board.walls.insert(id, WallWork { edge, opens_passage: true });
            }
            board.at.entry((job.spec.kind, job.spec.tile)).or_default().push(id);
            let kind = job.spec.kind.index();
            match job.state {
                JobState::Open => {
                    board.open_by_age[kind].insert((job.posted, id));
                    if job.parked {
                        board.parked_count[kind] += 1;
                    } else {
                        board.claimable[job.spec.kind.role().index()].insert(
                            job.key,
                            id,
                            job.spec.tile,
                        );
                    }
                }
                JobState::Claimed => {
                    if let Some(worker) = job.worker {
                        board.claimed.insert(id, worker);
                    }
                    board.claimed_count[kind] += 1;
                }
                JobState::Done | JobState::Cancelled => {}
            }
            board.jobs.insert(id, job);
        }
        for ids in board.at.values_mut() {
            ids.sort();
        }
        board
    }
}
