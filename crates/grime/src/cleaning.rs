//! Cleaning, deep-cleaning and bin-emptying jobs: posting, re-prioritising,
//! cancelling, and applying the work when it is done.

use std::collections::{BTreeMap, BTreeSet};

use bevy::prelude::*;
use build::ObjectIndex;
use fields::Fields;
use grid::Grid;
use jobs::JobBoard;
use protocol::build::PlacedObject;
use protocol::clock::GameClock;
use protocol::coords::TilePos;
use protocol::defs::GameData;
use protocol::grime::{Bin, ENCRUSTED_GRIME, GrimeStage, JobPriority, is_encrusted};
use protocol::jobs::{JobFinished, JobId, JobKind, JobSpec, JobState};

use crate::{CRUST, GRIME, LITTER, Surface, is_covered, surface, tuning};

/// The jobs this crate has on the board. Server only.
#[derive(Resource, Default, Debug)]
pub struct CleaningJobs {
    /// The `CleanTile` job posted for each tile, ordinary or deep.
    pub tiles: BTreeMap<TilePos, JobId>,
    /// Which of the `CleanTile` jobs posted are deep cleans. Kept until the
    /// job is applied or withdrawn.
    pub deep: BTreeSet<JobId>,
    /// The `EmptyBin` job posted for each bin.
    pub bins: BTreeMap<Entity, JobId>,
}

impl CleaningJobs {
    pub fn tile(&self, tile: TilePos) -> Option<JobId> {
        self.tiles.get(&tile).copied()
    }

    pub fn bin(&self, bin: Entity) -> Option<JobId> {
        self.bins.get(&bin).copied()
    }

    /// Whether `id` was posted as a deep clean.
    pub fn is_deep(&self, id: JobId) -> bool {
        self.deep.contains(&id)
    }

    /// Jobs posted and not yet done or withdrawn, as of the last scan.
    pub fn len(&self) -> usize {
        self.tiles.len() + self.bins.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty() && self.bins.is_empty()
    }
}

/// The ordinary cleaning job for a tile with this much grime and litter.
pub fn clean_spec(tile: TilePos, grime: u8, litter: u8) -> JobSpec {
    let mut steps = 0u32;
    if grime >= tuning::CLEAN_AT_GRIME {
        // Nothing extra for dusty, one for grimy, two for filthy.
        steps += GrimeStage::of(grime).index().saturating_sub(1) as u32;
    }
    if litter > 0 {
        steps +=
            tuning::LITTER_PRIORITY as u32 + (litter / tuning::LITTER_PRIORITY_STEP.max(1)) as u32;
    }
    let priority = JobPriority::raised(tuning::CLEAN_PRIORITY, steps.min(u8::MAX as u32) as u8)
        .min(tuning::CLEAN_PRIORITY_MAX);
    let work = tuning::CLEAN_WORK_BASE
        + grime as u32 / 10 * tuning::CLEAN_WORK_PER_10_GRIME
        + litter as u32 * tuning::CLEAN_WORK_PER_LITTER;
    JobSpec {
        kind: JobKind::CleanTile,
        tile,
        object: None,
        work,
        priority,
    }
}

/// The deep clean of an encrusted tile with this much litter on it.
pub fn deep_spec(tile: TilePos, litter: u8) -> JobSpec {
    JobSpec {
        kind: JobKind::CleanTile,
        tile,
        object: None,
        work: tuning::DEEP_CLEAN_WORK + litter as u32 * tuning::CLEAN_WORK_PER_LITTER,
        priority: tuning::DEEP_CLEAN_PRIORITY,
    }
}

/// The job for emptying `bin`.
pub fn empty_spec(bin: Entity, object: &PlacedObject, state: &Bin) -> JobSpec {
    JobSpec {
        kind: JobKind::EmptyBin,
        tile: object.origin,
        object: Some(bin),
        work: tuning::EMPTY_BIN_WORK,
        priority: if state.is_full() {
            tuning::FULL_BIN_PRIORITY
        } else {
            tuning::EMPTY_BIN_PRIORITY
        },
    }
}

/// Whether a tile needs ordinary cleaning.
fn is_dirty(grime: u8, litter: u8) -> bool {
    grime >= tuning::CLEAN_AT_GRIME || litter >= tuning::CLEAN_AT_LITTER
}

fn is_unfinished(board: &JobBoard, id: JobId) -> bool {
    matches!(board.state(id), Some(JobState::Open | JobState::Claimed))
}

/// Mops a tile: litter picked up, grime gone, and some of the neighbours'
/// grime. An encrusted tile keeps its crust and is left at
/// [`ENCRUSTED_GRIME`]: only [`deep_clean_tile`] shifts that.
pub fn clean_tile(fields: &mut Fields, tile: TilePos) {
    fields.clear(LITTER, tile);
    if is_encrusted(fields.get(CRUST, tile)) {
        let grime = fields.get(GRIME, tile);
        if grime != ENCRUSTED_GRIME {
            fields.set(GRIME, tile, ENCRUSTED_GRIME);
        }
    } else {
        fields.clear(GRIME, tile);
        fields.clear(CRUST, tile);
    }
    splash(fields, tile);
}

/// Deep cleans a tile with the scrubber, which takes in its eight
/// neighbours too: grime and crust gone from all nine, and the litter on
/// the tile itself.
pub fn deep_clean_tile(fields: &mut Fields, tile: TilePos) {
    fields.clear(LITTER, tile);
    for dz in -1..=1 {
        for dx in -1..=1 {
            let next = tile.offset(dx, dz);
            fields.clear(GRIME, next);
            fields.clear(CRUST, next);
        }
    }
}

/// Mopping wipes some grime off the eight neighbours too, though never an
/// encrusted one below [`ENCRUSTED_GRIME`].
fn splash(fields: &mut Fields, tile: TilePos) {
    let keep = 100u32.saturating_sub(tuning::CLEAN_SPLASH_PERCENT);
    for dz in -1..=1 {
        for dx in -1..=1 {
            if dx == 0 && dz == 0 {
                continue;
            }
            let next = tile.offset(dx, dz);
            let grime = fields.get(GRIME, next) as u32;
            if grime == 0 {
                continue;
            }
            let mut left = (grime * keep / 100) as u8;
            if is_encrusted(fields.get(CRUST, next)) {
                left = left.max(ENCRUSTED_GRIME.min(grime as u8));
            }
            fields.set(GRIME, next, left);
        }
    }
}

/// Applies the effect of finished cleaning and emptying jobs.
pub(crate) fn apply_finished(
    mut finished: MessageReader<JobFinished>,
    mut fields: ResMut<Fields>,
    mut bins: Query<&mut Bin>,
    mut jobs: ResMut<CleaningJobs>,
) {
    for done in finished.read() {
        let spec = done.spec;
        match spec.kind {
            JobKind::CleanTile => {
                if jobs.deep.remove(&done.id) {
                    deep_clean_tile(&mut fields, spec.tile);
                } else {
                    clean_tile(&mut fields, spec.tile);
                }
                if jobs.tile(spec.tile) == Some(done.id) {
                    jobs.tiles.remove(&spec.tile);
                }
            }
            JobKind::EmptyBin => {
                let Some(entity) = spec.object else {
                    continue;
                };
                if let Ok(mut bin) = bins.get_mut(entity)
                    && bin.fill > 0
                {
                    bin.fill = 0;
                }
                if jobs.bin(entity) == Some(done.id) {
                    jobs.bins.remove(&entity);
                }
            }
            JobKind::Repair | JobKind::ClearNest | JobKind::Build => {}
        }
    }
}

/// Every [`tuning::JOB_SCAN_TICKS`]: applies the surface rule, withdraws
/// jobs that no longer apply, and posts or raises the ones that do.
pub(crate) fn scan_jobs(
    clock: Res<GameClock>,
    grid: Res<Grid>,
    index: Res<ObjectIndex>,
    data: Res<GameData>,
    bins: Query<(Entity, &PlacedObject, &Bin)>,
    mut fields: ResMut<Fields>,
    mut board: ResMut<JobBoard>,
    mut jobs: ResMut<CleaningJobs>,
) {
    let now = clock.tick;
    if !now.is_multiple_of(tuning::JOB_SCAN_TICKS) {
        return;
    }
    sweep_surfaces(&grid, &index, &data, &mut fields);

    let jobs = &mut *jobs;
    // Withdraw what no longer applies; forget what the board has finished.
    // A finished deep clean stays marked until it is applied.
    let CleaningJobs {
        tiles,
        deep,
        bins: bin_jobs,
    } = &mut *jobs;
    tiles.retain(|&tile, &mut id| {
        if !is_unfinished(&board, id) {
            return false;
        }
        let encrusted = is_encrusted(fields.get(CRUST, tile));
        let (grime, litter) = (fields.get(GRIME, tile), fields.get(LITTER, tile));
        let keep = if deep.contains(&id) {
            encrusted
        } else {
            encrusted || grime >= tuning::CANCEL_BELOW_GRIME || litter > 0
        };
        if !keep {
            board.cancel(id);
            deep.remove(&id);
        }
        keep
    });
    deep.retain(|&id| !matches!(board.state(id), None | Some(JobState::Cancelled)));
    bin_jobs.retain(|&entity, &mut id| {
        if !is_unfinished(&board, id) {
            return false;
        }
        if bins.get(entity).is_ok_and(|(_, _, bin)| bin.fill > 0) {
            return true;
        }
        board.cancel(id);
        false
    });

    // One job per dirty or encrusted tile; raise open ones that got dirtier.
    let wanted: BTreeSet<TilePos> = fields
        .nonzero(GRIME)
        .filter(|&(_, grime)| grime >= tuning::CLEAN_AT_GRIME)
        .chain(
            fields
                .nonzero(LITTER)
                .filter(|&(_, litter)| litter >= tuning::CLEAN_AT_LITTER),
        )
        .chain(
            fields
                .nonzero(CRUST)
                .filter(|&(_, crust)| is_encrusted(crust)),
        )
        .map(|(tile, _)| tile)
        .collect();
    for tile in wanted {
        let (grime, litter) = (fields.get(GRIME, tile), fields.get(LITTER, tile));
        let encrusted = is_encrusted(fields.get(CRUST, tile));
        if !encrusted && !is_dirty(grime, litter) {
            continue;
        }
        let spec = if encrusted {
            deep_spec(tile, litter)
        } else {
            clean_spec(tile, grime, litter)
        };
        match jobs.tile(tile) {
            Some(id) if jobs.is_deep(id) == encrusted => {
                // The right kind of job already: raise it if the tile got
                // worse, keeping its progress and worker.
                if board
                    .job(id)
                    .is_some_and(|job| spec.priority > job.spec.priority)
                {
                    board.set_priority(id, spec.priority);
                }
            }
            Some(id) => {
                // An ordinary job on a tile that has since encrusted. Swap it
                // for a deep clean if nobody has started; otherwise let it
                // finish, and the deep clean follows.
                let untouched = board
                    .job(id)
                    .is_some_and(|job| job.state == JobState::Open && job.progress == 0);
                if untouched {
                    board.cancel(id);
                    jobs.deep.remove(&id);
                    post(jobs, &mut board, tile, spec, encrusted);
                }
            }
            None => {
                // Someone else's cleaning job already covers it.
                if board.open_job(JobKind::CleanTile, tile).is_none() {
                    post(jobs, &mut board, tile, spec, encrusted);
                }
            }
        }
    }

    let mut full: Vec<(Entity, &PlacedObject, &Bin)> = bins
        .iter()
        .filter(|(_, _, bin)| bin.fill >= tuning::EMPTY_BIN_AT.min(bin.capacity))
        .collect();
    full.sort_by_key(|(entity, object, _)| (build::ObjectKey::of(object), *entity));
    for (entity, object, bin) in full {
        let spec = empty_spec(entity, object, bin);
        match jobs.bin(entity) {
            Some(id) => {
                if board
                    .job(id)
                    .is_some_and(|job| spec.priority > job.spec.priority)
                {
                    board.set_priority(id, spec.priority);
                }
            }
            None => {
                jobs.bins.insert(entity, board.post(spec));
            }
        }
    }
}

fn post(jobs: &mut CleaningJobs, board: &mut JobBoard, tile: TilePos, spec: JobSpec, deep: bool) {
    let id = board.post(spec);
    jobs.tiles.insert(tile, id);
    if deep {
        jobs.deep.insert(id);
    }
}

/// Grime and crust only lie on hard surfaces, and nothing lies under an
/// object that blocks movement.
fn sweep_surfaces(grid: &Grid, index: &ObjectIndex, data: &GameData, fields: &mut Fields) {
    let bare = |tile| surface(grid, index, tile) != Surface::Hard || is_covered(index, data, tile);
    fields.map_nonzero(GRIME, |tile, grime| if bare(tile) { 0 } else { grime });
    fields.map_nonzero(CRUST, |tile, crust| if bare(tile) { 0 } else { crust });
    fields.map_nonzero(LITTER, |tile, litter| {
        if is_covered(index, data, tile) {
            0
        } else {
            litter
        }
    });
}
