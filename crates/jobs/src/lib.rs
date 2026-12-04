//! The job board: units of work posted by world state and claimed by staff
//! by role and priority. Headless.
//!
//! Shared types live in `protocol::jobs`; this crate owns the [`JobBoard`],
//! registers [`JobFinished`] and replicates the [`JobSummary`]. Individual
//! jobs stay on the server.
//!
//! # Use
//!
//! - **Posters** (grime, wear, pests) take `ResMut<JobBoard>`, call
//!   [`JobBoard::post`] (check [`JobBoard::open_job`] first to avoid posting
//!   the same work twice) and [`JobBoard::cancel`], raise or lower urgent
//!   work with [`JobBoard::set_priority`] (progress is kept), and apply the
//!   effect when they read [`JobFinished`]. Finished messages are sent in
//!   [`clock::SimSet::Late`] of the tick the work was done.
//! - **Workers** carry a [`Worker`] naming their role, the walkable tile they
//!   are on and the job in hand. They call [`JobBoard::claim`], walk to the
//!   returned stand tile, call [`JobBoard::work`] each tick there, and hand
//!   jobs back with [`JobBoard::release`] or [`JobBoard::give_up`]. A claimed
//!   job whose worker is gone, or whose [`Worker::job`] names something else,
//!   goes back to open at the start of the next tick.
//!
//! Tuning values are in [`tuning`].

mod board;
mod save;
pub mod tuning;

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use clock::SimSet;
use nav::{NavGrid, NavSystems};
use net::is_server;
use protocol::clock::GameClock;
use protocol::coords::TilePos;
use protocol::jobs::{JobFinished, JobId, JobKind, JobSummary, StaffRole};

pub use board::{Claim, Job, JobBoard, Work, job_distance, stand_tile};

pub struct JobsPlugin;

/// The board's upkeep in [`SimSet::Main`]: hand back lost claims and park
/// unreachable jobs. Workers should run after it.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct JobsSystems;

impl Plugin for JobsPlugin {
    fn build(&self, app: &mut App) {
        ::save::SaveAppExt::add_save_section::<save::JobsSection>(app);
        app.init_resource::<JobBoard>()
            .add_message::<JobFinished>()
            .replicate_resource::<JobSummary>()
            .add_systems(Startup, spawn_summary.run_if(is_server))
            .configure_sets(FixedUpdate, JobsSystems.in_set(SimSet::Main))
            .add_systems(
                FixedUpdate,
                sync_board_clock
                    .after(SimSet::Clock)
                    .before(SimSet::Main)
                    .after(NavSystems)
                    .run_if(is_server),
            )
            .add_systems(
                FixedUpdate,
                (release_lost_claims, refresh_reachability)
                    .chain()
                    .in_set(JobsSystems),
            )
            .add_systems(
                FixedUpdate,
                (send_finished, publish_summary)
                    .chain()
                    .in_set(clock::SimStep::Books),
            );
    }
}

/// Something that takes jobs from the board. The staff in `peons` carry it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Worker {
    pub role: StaffRole,
    /// A walkable tile the worker is on or next to. Kept current by its owner.
    pub tile: TilePos,
    /// The job in hand, if any.
    pub job: Option<JobId>,
}

impl Worker {
    pub fn new(role: StaffRole, tile: TilePos) -> Self {
        Self {
            role,
            tile,
            job: None,
        }
    }
}

fn spawn_summary(mut commands: Commands) {
    commands.spawn((JobSummary::default(), Replicated));
}

fn sync_board_clock(clock: Res<GameClock>, mut board: ResMut<JobBoard>) {
    if board.now() != clock.tick {
        board.set_now(clock.tick);
    }
}

fn release_lost_claims(mut board: ResMut<JobBoard>, workers: Query<&Worker>) {
    board.release_lost(|entity, id| workers.get(entity).is_ok_and(|w| w.job == Some(id)));
}

fn refresh_reachability(
    mut board: ResMut<JobBoard>,
    nav: Res<NavGrid>,
    workers: Query<(Entity, &Worker)>,
) {
    let mut list: Vec<(Entity, StaffRole, TilePos)> = workers
        .iter()
        .map(|(entity, worker)| (entity, worker.role, worker.tile))
        .collect();
    list.sort_by_key(|(entity, ..)| *entity);
    board.refresh_reachability(&nav, &list);
}

fn send_finished(mut board: ResMut<JobBoard>, mut finished: MessageWriter<JobFinished>) {
    let done = board.drain_finished();
    if !done.is_empty() {
        finished.write_batch(done);
    }
}

fn publish_summary(board: Res<JobBoard>, summary: Option<ResMut<JobSummary>>) {
    let Some(mut summary) = summary else {
        return;
    };
    let next = JobSummary {
        kinds: JobKind::ALL.map(|kind| board.kind_summary(kind)).to_vec(),
        done: board.done(),
    };
    summary.set_if_neq(next);
}

#[cfg(test)]
mod tests;
