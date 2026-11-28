//! The jobs crate's save section: the board, each worker's `Worker`, and
//! the `JobFinished` messages of the last tick, which their readers (grime,
//! wear, pests) only read on the next one.
//! The published summary is kept as it was until the next tick.

use ::save::{SaveEntities, Section};
use bevy::prelude::*;
use protocol::coords::TilePos;
use protocol::jobs::{JobFinished, JobId, JobSpec, JobSummary, StaffRole};
use serde::{Deserialize, Serialize};

use crate::board::SavedBoard;
use crate::{JobBoard, Worker};

#[derive(Serialize, Deserialize)]
struct SavedWorker {
    #[serde(with = "protocol::entity_serde")]
    entity: Entity,
    role: StaffRole,
    tile: TilePos,
    job: Option<JobId>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct JobsSection {
    board: SavedBoard,
    /// Workers belong to the peons' section; only their `Worker` is here.
    workers: Vec<SavedWorker>,
    summary: Option<JobSummary>,
    /// Sent at the end of the tick saved after, not yet read.
    in_flight: Vec<SavedFinished>,
}

#[derive(Serialize, Deserialize)]
struct SavedFinished {
    id: JobId,
    spec: JobSpec,
    #[serde(with = "protocol::save::entity_opt")]
    worker: Option<Entity>,
}

impl Section for JobsSection {
    const NAME: &'static str = "jobs";

    fn capture(world: &mut World, _: &mut SaveEntities) -> Self {
        let board_ref = world.resource::<JobBoard>();
        let last: std::collections::HashSet<JobId> =
            board_ref.finished_at(board_ref.now()).collect();
        let board = board_ref.to_saved();
        let in_flight = world
            .get_resource::<Messages<JobFinished>>()
            .map(|messages| {
                messages
                    .get_cursor()
                    .read(messages)
                    .filter(|m| last.contains(&m.id))
                    .map(|m| SavedFinished {
                        id: m.id,
                        spec: m.spec,
                        worker: m.worker,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let workers = ::save::entities_with::<Worker>(world)
            .into_iter()
            .filter_map(|entity| {
                let worker = world.get::<Worker>(entity)?;
                Some(SavedWorker {
                    entity,
                    role: worker.role,
                    tile: worker.tile,
                    job: worker.job,
                })
            })
            .collect();
        Self {
            board,
            workers,
            summary: world.get_resource::<JobSummary>().cloned(),
            in_flight,
        }
    }

    fn restore(self, world: &mut World) -> Result<(), String> {
        world.insert_resource(JobBoard::from_saved(self.board));
        for saved in self.workers {
            ::save::put(
                world,
                saved.entity,
                Some(Worker {
                    role: saved.role,
                    tile: saved.tile,
                    job: saved.job,
                }),
            );
        }
        if let Some(summary) = self.summary {
            ::save::replace(world, summary)?;
        }
        for m in self.in_flight {
            world.write_message(JobFinished {
                id: m.id,
                spec: m.spec,
                worker: m.worker,
            });
        }
        Ok(())
    }
}
