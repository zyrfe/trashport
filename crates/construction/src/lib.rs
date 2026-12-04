//! Construction: technicians build what the player lays out. Headless.
//!
//! With `build::Construction::Staffed`, the build crate turns each
//! accepted command into [`Blueprint`]s, paid for when ordered: one per
//! floor tile, wall edge and object, and one per object to take apart. This
//! crate gets them built.
//!
//! # Life of a blueprint
//!
//! 1. **Waiting.** Every [`tuning::READY_CHECK_TICKS`] each blueprint with
//!    no job is checked against the world as it stands, with the same rules
//!    the server builds by ([`status`]). Work that needs other work done
//!    first waits: an upstairs floor for the floor beneath it, an object for
//!    the floor it stands on or the object it replaces to be taken away.
//! 2. **Posted.** Once it can be done, a [`JobKind::Build`] job goes on the
//!    board ([`BlueprintJob`]) for a technician to claim. Floors and walls
//!    are worked from the tile; an object from beside its footprint, so the
//!    technician is not inside it when it is finished.
//! 3. **Built.** When the job is finished the work is checked once more
//!    and applied with `build::apply_plan`, and the blueprint goes. Work
//!    that has become pointless (the wall is already down) just goes; work
//!    that can no longer be done waits again for a fresh job.
//!
//! Calling a blueprint off (bulldozing it, through the build rules)
//! despawns it, and its job is withdrawn ([`withdraw_job`]).
//!
//! Tuning values are in [`tuning`].

mod save;
mod ordering;
pub mod tuning;

use bevy::prelude::*;
use build::{
    BuildChange, BuildContext, BuildPlan, BuildRejection, ObjectIndex, check_floor_placement,
    check_floor_removal, check_object_placement, check_stairs_placement, check_stairs_removal,
    check_wall_placement,
};
use clock::SimStep;
use grid::Grid;
use jobs::{JobBoard, JobsSystems};
use nav::NavGrid;
use net::is_server;
use protocol::build::{
    Blueprint, BlueprintWork, FloorId, PlacedObject, StairsLayout, WallId, footprint_rect,
};
use protocol::clock::GameClock;
use protocol::coords::TilePos;
use protocol::defs::GameData;
use protocol::jobs::{JobFinished, JobId, JobKind, JobSpec};
use protocol::site::Site;
use serde::{Deserialize, Serialize};

pub struct ConstructionPlugin;

/// Construction's work in [`SimStep::Upkeep`], after the job board's and
/// after pests and wear ([`clock::UpkeepStep`]), so finished work lands at
/// the end of the tick and nothing built is worn in the tick it appears.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ConstructionSystems;

impl Plugin for ConstructionPlugin {
    fn build(&self, app: &mut App) {
        ::save::SaveAppExt::add_save_section::<save::ConstructionSection>(app);
        ordering::install(app);
        app.init_resource::<FinishedWork>()
            .add_observer(withdraw_job)
            .add_observer(withdraw_old_equipment_jobs)
            .add_systems(
                FixedUpdate,
                register_wall_jobs.in_set(clock::SimSet::Clock),
            )
            .configure_sets(
                FixedUpdate,
                ConstructionSystems
                    .in_set(SimStep::Upkeep)
                    .after(JobsSystems)
                    .after(clock::UpkeepStep::Wear),
            )
            .add_systems(
                FixedUpdate,
                (collect_finished, apply_finished, post_ready_work)
                    .chain()
                    .in_set(ConstructionSystems)
                    .run_if(is_server),
            );
    }
}

fn withdraw_old_equipment_jobs(moved: On<build::EquipmentMoved>, mut board: ResMut<JobBoard>) {
    let jobs: Vec<_> = board
        .jobs()
        .filter(|(_, job)| job.spec.object == Some(moved.0))
        .map(|(id, _)| id)
        .collect();
    for id in jobs {
        board.cancel(id);
    }
}

/// Server: the build job posted for a blueprint.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlueprintJob(pub JobId);

/// Where a blueprint stands against the world as it is.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// It can be done now, by making these changes.
    Ready(Vec<BuildChange>),
    /// Something has to happen first.
    Waiting(BuildRejection),
    /// There is nothing left to do: the wall is already down, the object
    /// already gone.
    Moot,
}

/// What it would take to carry `work` out now. `ctx` should see the world
/// as built (see `BuildContext::as_built`).
pub fn status(ctx: &BuildContext, work: &BlueprintWork) -> Status {
    let ready = |result: Result<(), BuildRejection>, change: BuildChange| match result {
        Ok(()) => Status::Ready(vec![change]),
        Err(BuildRejection::NothingToChange | BuildRejection::NothingThere) => Status::Moot,
        Err(reason) => Status::Waiting(reason),
    };
    match work {
        BlueprintWork::Floor { tile, floor } if floor.is_none() => ready(
            check_floor_removal(ctx, *tile),
            BuildChange::Floor {
                tile: *tile,
                floor: FloorId::NONE,
            },
        ),
        BlueprintWork::Floor { tile, floor } => ready(
            check_floor_placement(ctx, *tile, *floor),
            BuildChange::Floor {
                tile: *tile,
                floor: *floor,
            },
        ),
        BlueprintWork::MoveObject { source, object } => {
            if standing(ctx.objects, source).is_none() {
                return Status::Moot;
            }
            let command = protocol::build::BuildCommand::MoveObject {
                source: source.clone(), origin: object.origin, rotation: object.rotation,
            };
            match build::plan(ctx, &command, None) {
                Ok(plan) => Status::Ready(plan.changes),
                Err(reason) => Status::Waiting(reason),
            }
        }
        BlueprintWork::MoveDoor { from, to, door, replacement } => {
            if ctx.wall(*from) != *door || ctx.wall(*to) != *replacement {
                return Status::Moot;
            }
            let command = protocol::build::BuildCommand::MoveDoor { from: *from, to: *to };
            match build::plan(ctx, &command, None) {
                Ok(plan) => Status::Ready(plan.changes),
                Err(reason) => Status::Waiting(reason),
            }
        }
        BlueprintWork::Wall { edge, wall } if wall.is_none() => {
            if ctx.has_wall(*edge) {
                Status::Ready(vec![BuildChange::Wall {
                    edge: *edge,
                    wall: WallId::NONE,
                }])
            } else {
                Status::Moot
            }
        }
        BlueprintWork::Wall { edge, wall } => ready(
            check_wall_placement(ctx, *edge, *wall),
            BuildChange::Wall {
                edge: *edge,
                wall: *wall,
            },
        ),
        BlueprintWork::Object { object, .. } => {
            if let Err(reason) = check_object_placement(ctx, object) {
                return Status::Waiting(reason);
            }
            let mut changes = Vec::new();
            if ctx.is_stairs(object) {
                match check_stairs_placement(ctx, object) {
                    Ok(cut) => changes.extend(cut.into_iter().map(|tile| BuildChange::Floor {
                        tile,
                        floor: FloorId::NONE,
                    })),
                    Err(reason) => return Status::Waiting(reason),
                }
            }
            changes.push(BuildChange::SpawnObject(object.clone()));
            Status::Ready(changes)
        }
        BlueprintWork::Demolish { object } => {
            let Some(entity) = standing(ctx.objects, object) else {
                return Status::Moot;
            };
            if ctx.is_stairs(object)
                && let Err(reason) = check_stairs_removal(
                    ctx,
                    build::StairsRef {
                        entity,
                        layout: StairsLayout::of(object),
                    },
                )
            {
                return Status::Waiting(reason);
            }
            Status::Ready(vec![BuildChange::DespawnObject {
                entity,
                object: object.clone(),
            }])
        }
    }
}

/// The standing object that is `object`: same kind, same place, same way
/// round.
fn standing(index: &ObjectIndex, object: &PlacedObject) -> Option<Entity> {
    let entity = index.at(object.origin, object.layer)?;
    let found = index.get(entity)?;
    (found.def == object.def && found.origin == object.origin && found.rotation == object.rotation)
        .then_some(entity)
}

/// Ticks of work `work` takes.
pub fn work_ticks(work: &BlueprintWork, data: &GameData) -> u32 {
    let object_work = |object: &PlacedObject| {
        let cost = data.object(&object.def).map_or(0, |def| def.cost).max(0);
        let extra = u32::try_from(cost / tuning::OBJECT_CREDITS_PER_TICK).unwrap_or(u32::MAX);
        tuning::OBJECT_WORK_BASE
            .saturating_add(extra)
            .min(tuning::OBJECT_WORK_MAX)
    };
    match work {
        BlueprintWork::Floor { floor, .. } if floor.is_none() => tuning::FLOOR_REMOVAL_WORK,
        BlueprintWork::Floor { .. } => tuning::FLOOR_WORK,
        BlueprintWork::Wall { wall, .. } if wall.is_none() => tuning::WALL_REMOVAL_WORK,
        BlueprintWork::Wall { .. } | BlueprintWork::MoveDoor { .. } => tuning::WALL_WORK,
        BlueprintWork::Object { object, .. } | BlueprintWork::MoveObject { object, .. } => object_work(object),
        BlueprintWork::Demolish { object } => {
            ((object_work(object) as f32 * tuning::DEMOLISH_FRACTION).round() as u32).max(1)
        }
    }
}

/// The tile a build job is posted at: where the work is, or for an object
/// to put together, a walkable tile beside its footprint, so whoever builds
/// it stands outside it. The worker stands on the tile if it can be walked,
/// otherwise beside it (see `jobs::stand_tile`).
///
/// Floor upstairs is worked from the tile beneath, reaching up: the first
/// floor of a new level has nothing beside it to stand on, and the stairs
/// up need that floor to land on. A wall upstairs with no floor to stand on
/// either side is worked from beneath too.
pub fn job_tile(work: &BlueprintWork, nav: &NavGrid) -> TilePos {
    let beneath = |tile: TilePos| match tile.level.checked_sub(1) {
        Some(level) => tile.with_level(level),
        None => tile,
    };
    match work {
        BlueprintWork::Floor { tile, .. } => beneath(*tile),
        BlueprintWork::Wall { edge, .. } | BlueprintWork::MoveDoor { to: edge, .. } => {
            let [a, b] = edge.tiles();
            if nav.is_walkable(a) {
                a
            } else if nav.is_walkable(b) {
                b
            } else {
                beneath(a)
            }
        }
        BlueprintWork::Object { object, .. } | BlueprintWork::MoveObject { object, .. } => beside(object, nav).unwrap_or(object.origin),
        BlueprintWork::Demolish { object } => object.origin,
    }
}

/// The first walkable tile around a footprint, front first: the row the
/// object faces, then its sides, then behind.
fn beside(object: &PlacedObject, nav: &NavGrid) -> Option<TilePos> {
    let rect = footprint_rect(object.origin, object.size);
    let level = rect.level;
    let row = |z: i32| (rect.min_x..=rect.max_x).map(move |x| TilePos::new(x, z, level));
    let column = |x: i32| (rect.min_z..=rect.max_z).map(move |z| TilePos::new(x, z, level));
    // A rotation of 0 faces +z; each quarter turn goes on to +x, -z, -x.
    let sides: [Vec<TilePos>; 4] = [
        row(rect.max_z + 1).collect(),
        column(rect.max_x + 1).collect(),
        row(rect.min_z - 1).collect(),
        column(rect.min_x - 1).collect(),
    ];
    let front = object.rotation.turns() as usize % 4;
    [front, (front + 1) % 4, (front + 3) % 4, (front + 2) % 4]
        .into_iter()
        .flat_map(|side| sides[side].iter().copied())
        .find(|&tile| nav.is_walkable(tile))
}

/// Server: the blueprints whose jobs were finished this tick, to build.
#[derive(Resource, Default, Debug)]
struct FinishedWork(Vec<(Entity, JobId)>);

fn collect_finished(
    mut finished: MessageReader<JobFinished>,
    blueprints: Query<(Entity, &BlueprintJob), With<Blueprint>>,
    mut work: ResMut<FinishedWork>,
) {
    let done: Vec<JobId> = finished
        .read()
        .filter(|done| done.spec.kind == JobKind::Build)
        .map(|done| done.id)
        .collect();
    if done.is_empty() {
        return;
    }
    work.0.extend(
        blueprints
            .iter()
            .filter(|(_, job)| done.contains(&job.0))
            .map(|(entity, job)| (entity, job.0)),
    );
}

/// Carries out the blueprints whose work was finished.
fn apply_finished(world: &mut World) {
    let finished = std::mem::take(&mut world.resource_mut::<FinishedWork>().0);
    for (entity, job) in finished {
        let Some(blueprint) = world.get::<Blueprint>(entity).cloned() else {
            continue;
        };
        if world.get::<BlueprintJob>(entity) != Some(&BlueprintJob(job)) {
            continue;
        }
        let verdict = match BuildContext::from_world(world) {
            Some(ctx) => status(&ctx.as_built(), &blueprint.work),
            None => continue,
        };
        match verdict {
            Status::Ready(changes) => {
                build::apply_plan(
                    world,
                    &BuildPlan {
                        changes,
                        cost: 0,
                        skipped: Vec::new(),
                    },
                );
                world.despawn(entity);
            }
            Status::Moot => {
                world.despawn(entity);
            }
            Status::Waiting(reason) => {
                debug!("built work can no longer be done ({reason}); waiting again");
                world.entity_mut(entity).remove::<BlueprintJob>();
            }
        }
    }
}

/// Posts a job for every blueprint that can now be started.
#[allow(clippy::too_many_arguments)]
fn post_ready_work(
    metas: Res<content::ModelMetas>,
    clock: Res<GameClock>,
    grid: Res<Grid>,
    site: Option<Res<Site>>,
    data: Res<GameData>,
    objects: Res<ObjectIndex>,
    nav: Res<NavGrid>,
    waiting: Query<(Entity, &Blueprint), Without<BlueprintJob>>,
    mut board: ResMut<JobBoard>,
    mut commands: Commands,
) {
    if !clock.tick.is_multiple_of(tuning::READY_CHECK_TICKS) {
        return;
    }
    let Some(site) = site else {
        return;
    };
    let ctx = BuildContext {
        grid: &grid,
        site: &site,
        data: &data,
        objects: &objects,
        plans: None,
        metas: &metas,
        moving: None,
    };
    for (entity, blueprint) in &waiting {
        match status(&ctx, &blueprint.work) {
            Status::Ready(_) => {
                let id = board.post(JobSpec {
                    kind: JobKind::Build,
                    tile: job_tile(&blueprint.work, &nav),
                    object: None,
                    work: work_ticks(&blueprint.work, &data),
                    priority: tuning::BUILD_PRIORITY,
                });
                commands.entity(entity).insert(BlueprintJob(id));
            }
            Status::Moot => {
                commands.entity(entity).despawn();
            }
            Status::Waiting(_) => {}
        }
    }
}

/// Rebuild the board's wall index as blueprints get jobs or return from a save.
fn register_wall_jobs(
    posted: Query<(&BlueprintJob, &Blueprint), Changed<BlueprintJob>>,
    data: Res<GameData>,
    mut board: ResMut<JobBoard>,
) {
    for (job, blueprint) in &posted {
        let (edge, opens_passage) = match blueprint.work {
            BlueprintWork::Wall { edge, wall } => (edge, wall.is_none() || data.wall_passable(wall)),
            BlueprintWork::MoveDoor { to, .. } => (to, true),
            _ => continue,
        };
        board.register_wall(job.0, edge, opens_passage);
    }
}

/// A blueprint called off, or built, takes its job off the board. A
/// finished job is already off it.
fn withdraw_job(
    remove: On<Remove<Blueprint>>,
    jobs: Query<&BlueprintJob>,
    board: Option<ResMut<JobBoard>>,
) {
    if let (Ok(job), Some(mut board)) = (jobs.get(remove.entity), board) {
        board.cancel(job.0);
    }
}

#[cfg(test)]
mod tests;
