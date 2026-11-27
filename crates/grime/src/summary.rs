//! The port's [`Cleanliness`] summary.

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use build::ObjectIndex;
use fields::Fields;
use grid::{Grid, Layer};
use protocol::clock::GameClock;
use protocol::defs::ObjectLayer;
use protocol::grime::{Bin, Cleanliness, GrimeStage, is_encrusted};

use crate::{CRUST, CleaningJobs, GRIME, LITTER, tuning};

pub(crate) fn spawn_cleanliness(mut commands: Commands) {
    commands.spawn((Cleanliness::default(), Replicated));
}

/// Refreshes the summary every [`tuning::SUMMARY_TICKS`].
pub(crate) fn refresh(
    clock: Res<GameClock>,
    grid: Res<Grid>,
    index: Res<ObjectIndex>,
    fields: Res<Fields>,
    bins: Query<&Bin>,
    jobs: Res<CleaningJobs>,
    cleanliness: Option<ResMut<Cleanliness>>,
) {
    if !clock.tick.is_multiple_of(tuning::SUMMARY_TICKS) {
        return;
    }
    let Some(mut cleanliness) = cleanliness else {
        return;
    };
    let mut next = measure(&grid, &index, &fields, bins.iter(), jobs.len() as u32);
    next.updated = clock.tick;
    cleanliness.set_if_neq(next);
}

/// Counts the mess and rates it. `updated` is left at 0.
pub fn measure<'a>(
    grid: &Grid,
    index: &ObjectIndex,
    fields: &Fields,
    bins: impl Iterator<Item = &'a Bin>,
    open_jobs: u32,
) -> Cleanliness {
    // Floors, plus pads and other ground objects laid on bare ground.
    let ground_only = index
        .iter()
        .filter(|(_, object)| object.layer == ObjectLayer::Ground)
        .flat_map(|(_, object)| object.tiles())
        .filter(|&tile| !grid.has_floor(tile))
        .count();
    let mut summary = Cleanliness {
        surface_tiles: (grid.count(Layer::Floor) + ground_only) as u32,
        open_jobs,
        ..default()
    };
    for (_, grime) in fields.nonzero(GRIME) {
        let stage = GrimeStage::of(grime);
        summary.dusty_tiles += (stage >= GrimeStage::Dusty) as u32;
        summary.dirty_tiles += (stage >= GrimeStage::Grimy) as u32;
        summary.filthy_tiles += (stage >= GrimeStage::Filthy) as u32;
    }
    summary.encrusted_tiles = fields
        .nonzero(CRUST)
        .filter(|&(_, crust)| is_encrusted(crust))
        .count() as u32;
    summary.litter = fields.total(LITTER) as u32;
    summary.littered_tiles = fields.count(LITTER) as u32;
    for bin in bins {
        summary.bins += 1;
        summary.full_bins += bin.is_full() as u32;
    }
    summary.rating = rate(&summary);
    summary
}

/// How bad a set of tiles looks, in "bad tiles": each counted by its stage
/// as [`tuning::STAGE_BADNESS`] says, and an encrusted one
/// [`tuning::ENCRUSTED_BADNESS`] more. Counts are cumulative, as in
/// [`Cleanliness`]: `dirty` includes `filthy`, `dusty` includes both.
pub fn badness(dusty: u32, dirty: u32, filthy: u32, encrusted: u32) -> f32 {
    let [dusty_bad, grimy_bad, filthy_bad] = tuning::STAGE_BADNESS;
    let only_dusty = dusty.saturating_sub(dirty) as f32;
    let only_grimy = dirty.saturating_sub(filthy) as f32;
    only_dusty * dusty_bad
        + only_grimy * grimy_bad
        + filthy as f32 * filthy_bad
        + encrusted as f32 * tuning::ENCRUSTED_BADNESS
}

/// The 0 to 100 rating for a set of counts: 100 less penalties for grime,
/// litter and full bins, as set out in [`tuning`].
pub fn rate(counts: &Cleanliness) -> u8 {
    let area = counts.surface_tiles.max(tuning::RATING_MIN_SURFACE) as f32;
    let bad = badness(
        counts.dusty_tiles,
        counts.dirty_tiles,
        counts.filthy_tiles,
        counts.encrusted_tiles,
    );
    let grime = (tuning::GRIME_PENALTY_SCALE * bad / area).min(tuning::GRIME_PENALTY_MAX);
    let litter = (tuning::LITTER_PENALTY_PER_100_TILES * counts.litter as f32 * 100.0 / area)
        .min(tuning::LITTER_PENALTY_MAX);
    let bins =
        (tuning::FULL_BIN_PENALTY * counts.full_bins as f32).min(tuning::FULL_BIN_PENALTY_MAX);
    (100.0 - grime - litter - bins).round().clamp(0.0, 100.0) as u8
}
