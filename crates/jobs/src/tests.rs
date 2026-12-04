use bevy::ecs::message::Messages;
use bevy_replicon::prelude::{ClientId, FromClient};
use protocol::build::{BuildCommand, WallId};
use protocol::coords::{Vertex, WallRun};
use protocol::jobs::{JobSpec, JobState};

use super::*;

fn app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        content::ContentPlugin::default(),
        net::NetPlugin::default(),
        clock::ClockPlugin,
        grid::GridPlugin::default(),
        build::BuildPlugin,
        nav::NavPlugin,
        JobsPlugin,
    ));
    app.finish();
    app.cleanup();
    app.update();
    app
}

fn tick(app: &mut App) {
    app.world_mut().run_schedule(FixedUpdate);
}

fn spec(kind: JobKind, x: i32, z: i32, priority: u8) -> JobSpec {
    JobSpec {
        kind,
        tile: TilePos::new(x, z, 0),
        object: None,
        work: 10,
        priority,
    }
}

fn with_board<R>(app: &mut App, f: impl FnOnce(&mut JobBoard, &NavGrid) -> R) -> R {
    app.world_mut()
        .resource_scope(|world, mut board: Mut<JobBoard>| {
            f(&mut board, world.resource::<NavGrid>())
        })
}

fn post(app: &mut App, spec: JobSpec) -> JobId {
    app.world_mut().resource_mut::<JobBoard>().post(spec)
}

fn worker(app: &mut App, role: StaffRole, x: i32, z: i32) -> Entity {
    app.world_mut()
        .spawn(Worker::new(role, TilePos::new(x, z, 0)))
        .id()
}

/// Claims for `worker` the way staff do, keeping its `Worker` in step.
fn claim(app: &mut App, worker: Entity) -> Option<Claim> {
    let w = *app.world().get::<Worker>(worker).unwrap();
    let claim = with_board(app, |board, nav| board.claim(worker, w.role, w.tile, nav));
    app.world_mut().get_mut::<Worker>(worker).unwrap().job = claim.map(|c| c.id);
    claim
}

fn finished(app: &mut App) -> Vec<JobFinished> {
    app.world_mut()
        .resource_mut::<Messages<JobFinished>>()
        .drain()
        .collect()
}

fn summary(app: &App) -> JobSummary {
    app.world().resource::<JobSummary>().clone()
}

fn wall(app: &mut App, a: (i32, i32), b: (i32, i32), place: bool) {
    let run = WallRun::between(Vertex::new(a.0, a.1, 0), Vertex::new(b.0, b.1, 0));
    let message = if place {
        BuildCommand::PlaceWalls {
            run,
            wall: WallId(1),
        }
    } else {
        BuildCommand::RemoveWalls { run }
    };
    app.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message,
    });
    app.update();
}

/// Walls round the tiles `(x0..x1, z0..z1)`.
fn boxed(app: &mut App, x0: i32, z0: i32, x1: i32, z1: i32, place: bool) {
    wall(app, (x0, z0), (x1, z0), place);
    wall(app, (x0, z1), (x1, z1), place);
    wall(app, (x0, z0), (x0, z1), place);
    wall(app, (x1, z0), (x1, z1), place);
}

#[test]
fn posting_cancelling_and_looking_up() {
    let mut app = app();
    let tile = TilePos::new(5, 5, 0);
    let a = post(&mut app, spec(JobKind::CleanTile, 5, 5, 1));
    let b = post(&mut app, spec(JobKind::EmptyBin, 5, 5, 1));
    assert_ne!(a, b);
    let board = app.world().resource::<JobBoard>();
    assert_eq!(board.state(a), Some(JobState::Open));
    assert_eq!(board.open_job(JobKind::CleanTile, tile), Some(a));
    assert_eq!(board.open_job(JobKind::EmptyBin, tile), Some(b));
    assert_eq!(board.open_job(JobKind::Repair, tile), None);
    assert_eq!(board.state(JobId(999)), None);

    app.world_mut().resource_mut::<JobBoard>().cancel(a);
    let board = app.world().resource::<JobBoard>();
    assert_eq!(board.state(a), Some(JobState::Cancelled));
    assert_eq!(board.open_job(JobKind::CleanTile, tile), None);
    assert_eq!(board.len(), 1);

    // Completing without a worker still tells the poster.
    assert!(app.world_mut().resource_mut::<JobBoard>().complete(b));
    tick(&mut app);
    let done = finished(&mut app);
    assert_eq!(done.len(), 1);
    assert_eq!((done[0].id, done[0].worker), (b, None));
    assert_eq!(done[0].spec.kind, JobKind::EmptyBin);
    let board = app.world().resource::<JobBoard>();
    assert_eq!(board.state(b), Some(JobState::Done));
    assert!(board.is_empty());
    // Cancelling a finished job changes nothing.
    app.world_mut().resource_mut::<JobBoard>().cancel(b);
    assert_eq!(
        app.world().resource::<JobBoard>().state(b),
        Some(JobState::Done)
    );
}

#[test]
fn claims_go_by_role() {
    let mut app = app();
    let repair = post(&mut app, spec(JobKind::Repair, 10, 10, 9));
    let clean = post(&mut app, spec(JobKind::CleanTile, 30, 30, 0));
    let janitor = worker(&mut app, StaffRole::Janitor, 10, 11);
    let technician = worker(&mut app, StaffRole::Technician, 30, 31);
    tick(&mut app);
    // The janitor walks past the urgent repair to the cleaning.
    assert_eq!(claim(&mut app, janitor).map(|c| c.id), Some(clean));
    assert_eq!(claim(&mut app, janitor), None, "nothing left for janitors");
    let got = claim(&mut app, technician).unwrap();
    assert_eq!(got.id, repair);
    assert_eq!(got.spec.kind.role(), StaffRole::Technician);
    assert_eq!(
        app.world().resource::<JobBoard>().state(repair),
        Some(JobState::Claimed)
    );
}

#[test]
fn higher_priority_first_then_nearest() {
    let mut app = app();
    let near_low = post(&mut app, spec(JobKind::CleanTile, 11, 10, 1));
    let far_high = post(&mut app, spec(JobKind::CleanTile, 60, 60, 3));
    let near_high = post(&mut app, spec(JobKind::EmptyBin, 14, 10, 3));
    let farther_high = post(&mut app, spec(JobKind::ClearNest, 20, 10, 3));
    let janitor = worker(&mut app, StaffRole::Janitor, 10, 10);
    tick(&mut app);
    let order: Vec<JobId> = (0..4)
        .map(|_| {
            let got = claim(&mut app, janitor).unwrap();
            got.id
        })
        .collect();
    assert_eq!(order, [near_high, farther_high, far_high, near_low]);
}

#[test]
fn old_jobs_rise_in_priority() {
    let mut app = app();
    let step = tuning::AGE_STEP_TICKS;
    app.world_mut().resource_mut::<JobBoard>().set_now(1000);
    let far = post(&mut app, spec(JobKind::CleanTile, 80, 80, 2));
    let janitor = worker(&mut app, StaffRole::Janitor, 10, 10);
    // Fresh work nearby, of the same priority, posted a little later.
    app.world_mut()
        .resource_mut::<JobBoard>()
        .set_now(1000 + step - 1);
    let near = post(&mut app, spec(JobKind::CleanTile, 11, 10, 2));
    with_board(&mut app, |board, nav| {
        let w = [(janitor, StaffRole::Janitor, TilePos::new(10, 10, 0))];
        board.refresh_reachability(nav, &w);
        let job = board.job(far).unwrap();
        assert_eq!(job.effective_priority(board.now()), 2);
        // Still the same band: the nearer one wins.
        let got = board.claim(janitor, StaffRole::Janitor, TilePos::new(10, 10, 0), nav);
        assert_eq!(got.map(|c| c.id), Some(near));
        board.release(near, janitor);
        // Once the far one has waited an age step it outranks fresh work.
        board.set_now(1000 + step);
        assert_eq!(board.job(far).unwrap().effective_priority(board.now()), 3);
        let got = board.claim(janitor, StaffRole::Janitor, TilePos::new(10, 10, 0), nav);
        assert_eq!(got.map(|c| c.id), Some(far));
    });
}

#[test]
fn work_counts_ticks_and_finishes() {
    let mut app = app();
    let id = post(
        &mut app,
        JobSpec {
            work: 3,
            ..spec(JobKind::EmptyBin, 7, 7, 1)
        },
    );
    let janitor = worker(&mut app, StaffRole::Janitor, 7, 8);
    let stranger = worker(&mut app, StaffRole::Janitor, 7, 9);
    tick(&mut app);
    let got = claim(&mut app, janitor).unwrap();
    assert_eq!(
        got.stand,
        TilePos::new(7, 7, 0),
        "the tile itself is walkable"
    );
    tick(&mut app);
    assert_eq!(summary(&app).kind(JobKind::EmptyBin).claimed, 1);
    let mut board = app.world_mut().resource_mut::<JobBoard>();
    assert_eq!(board.work(id, stranger, 1), Work::Lost, "not theirs");
    assert_eq!(
        board.work(id, janitor, 1),
        Work::Progress { done: 1, total: 3 }
    );
    assert_eq!(
        board.work(id, janitor, 1),
        Work::Progress { done: 2, total: 3 }
    );
    assert_eq!(board.work(id, janitor, 1), Work::Finished);
    assert_eq!(board.work(id, janitor, 1), Work::Lost);
    tick(&mut app);
    let done = finished(&mut app);
    assert_eq!(done.len(), 1);
    assert_eq!(done[0].worker, Some(janitor));
    assert_eq!(done[0].spec.tile, TilePos::new(7, 7, 0));
    let summary = summary(&app);
    assert_eq!((summary.done, summary.open(), summary.claimed()), (1, 0, 0));
}

#[test]
fn lost_claims_go_back_to_open() {
    let mut app = app();
    let a = post(&mut app, spec(JobKind::CleanTile, 5, 5, 1));
    let b = post(&mut app, spec(JobKind::CleanTile, 6, 5, 1));
    let gone = worker(&mut app, StaffRole::Janitor, 5, 6);
    let fickle = worker(&mut app, StaffRole::Janitor, 6, 6);
    tick(&mut app);
    let first = claim(&mut app, gone).unwrap().id;
    let second = claim(&mut app, fickle).unwrap().id;
    assert_eq!([first, second], [a, b]);
    // Progress is kept when a job is handed back.
    app.world_mut().resource_mut::<JobBoard>().work(a, gone, 4);
    // One worker leaves; the other turns to something else.
    app.world_mut().despawn(gone);
    app.world_mut().get_mut::<Worker>(fickle).unwrap().job = Some(JobId(12345));
    tick(&mut app);
    let board = app.world().resource::<JobBoard>();
    assert_eq!(board.state(a), Some(JobState::Open));
    assert_eq!(board.state(b), Some(JobState::Open));
    assert_eq!(board.job(a).unwrap().progress, 4);
    assert_eq!(board.job(a).unwrap().remaining(), 6);
    assert_eq!(summary(&app).kind(JobKind::CleanTile).open, 2);
}

#[test]
fn unreachable_jobs_are_parked_until_the_map_changes() {
    let mut app = app();
    // A sealed room round tiles 20..=22 x 20..=22.
    boxed(&mut app, 20, 20, 23, 23, true);
    let inside = post(&mut app, spec(JobKind::CleanTile, 21, 21, 5));
    let outside = post(&mut app, spec(JobKind::CleanTile, 40, 40, 1));
    let janitor = worker(&mut app, StaffRole::Janitor, 10, 10);
    tick(&mut app);
    let checked = app.world().resource::<JobBoard>().checked();
    let board = app.world().resource::<JobBoard>();
    assert!(board.job(inside).unwrap().parked);
    assert!(!board.job(outside).unwrap().parked);
    assert_eq!(board.claimable(StaffRole::Janitor), 1);
    assert_eq!(summary(&app).kind(JobKind::CleanTile).unreachable, 1);
    assert_eq!(summary(&app).kind(JobKind::CleanTile).open, 2);
    // Nothing is re-checked while the map stays as it is.
    for _ in 0..20 {
        tick(&mut app);
    }
    assert_eq!(app.world().resource::<JobBoard>().checked(), checked);
    assert_eq!(claim(&mut app, janitor).map(|c| c.id), Some(outside));
    // Open a door: the parked job comes back.
    wall(&mut app, (21, 20), (22, 20), false);
    tick(&mut app);
    let board = app.world().resource::<JobBoard>();
    assert!(!board.job(inside).unwrap().parked);
    assert!(board.checked() > checked);
    app.world_mut().get_mut::<Worker>(janitor).unwrap().job = None;
    tick(&mut app);
    assert_eq!(claim(&mut app, janitor).map(|c| c.id), Some(inside));
}

#[test]
fn a_docked_hull_blocks_existing_work_until_departure() {
    let mut app = app();
    let job = post(&mut app, spec(JobKind::CleanTile, 20, 20, 1));
    let janitor = worker(&mut app, StaffRole::Janitor, 10, 10);
    tick(&mut app);
    assert_eq!(summary(&app).kind(JobKind::CleanTile).unreachable, 0);

    let ship = app.world_mut().spawn_empty().id();
    let hull = (19..=21).flat_map(|x| (19..=21).map(move |z| TilePos::new(x, z, 0))).collect();
    app.world_mut().resource_mut::<nav::NavBlockers>().set(ship, hull);
    app.update();
    tick(&mut app);
    assert_eq!(summary(&app).kind(JobKind::CleanTile).unreachable, 1);
    assert!(claim(&mut app, janitor).is_none());

    app.world_mut().resource_mut::<nav::NavBlockers>().clear(ship);
    app.update();
    tick(&mut app);
    assert_eq!(summary(&app).kind(JobKind::CleanTile).unreachable, 0);
    assert_eq!(claim(&mut app, janitor).unwrap().id, job);
}

#[test]
fn a_role_with_nobody_parks_nothing() {
    let mut app = app();
    boxed(&mut app, 20, 20, 23, 23, true);
    let inside = post(&mut app, spec(JobKind::Repair, 21, 21, 1));
    tick(&mut app);
    assert!(
        !app.world()
            .resource::<JobBoard>()
            .job(inside)
            .unwrap()
            .parked
    );
    // A technician turns up outside: now it is out of everyone's reach.
    worker(&mut app, StaffRole::Technician, 5, 5);
    tick(&mut app);
    assert!(
        app.world()
            .resource::<JobBoard>()
            .job(inside)
            .unwrap()
            .parked
    );
}

#[test]
fn a_job_given_up_is_not_offered_again_until_the_map_changes() {
    let mut app = app();
    let id = post(&mut app, spec(JobKind::CleanTile, 30, 30, 1));
    let janitor = worker(&mut app, StaffRole::Janitor, 10, 10);
    tick(&mut app);
    assert_eq!(claim(&mut app, janitor).map(|c| c.id), Some(id));
    with_board(&mut app, |board, nav| board.give_up(id, janitor, nav));
    app.world_mut().get_mut::<Worker>(janitor).unwrap().job = None;
    assert_eq!(
        app.world().resource::<JobBoard>().state(id),
        Some(JobState::Open)
    );
    assert_eq!(claim(&mut app, janitor), None, "shunned");
    let other = worker(&mut app, StaffRole::Janitor, 12, 12);
    assert_eq!(claim(&mut app, other).map(|c| c.id), Some(id), "others may");
    with_board(&mut app, |board, _| board.release(id, other));
    app.world_mut().get_mut::<Worker>(other).unwrap().job = None;
    let revision = app.world().resource::<NavGrid>().revision();
    wall(&mut app, (50, 50), (51, 50), true);
    assert_ne!(app.world().resource::<NavGrid>().revision(), revision);
    assert_eq!(
        claim(&mut app, janitor).map(|c| c.id),
        Some(id),
        "map changed"
    );
}

#[test]
fn unwalkable_job_tiles_are_worked_from_a_neighbour() {
    let mut app = app();
    app.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message: BuildCommand::PlaceObject {
            def: "trash_bin".into(),
            origin: TilePos::new(15, 15, 0),
            rotation: default(),
        },
    });
    app.update();
    let id = post(&mut app, spec(JobKind::EmptyBin, 15, 15, 1));
    let janitor = worker(&mut app, StaffRole::Janitor, 15, 25);
    tick(&mut app);
    let got = claim(&mut app, janitor).unwrap();
    assert_eq!(got.id, id);
    assert_eq!(
        got.stand,
        TilePos::new(15, 16, 0),
        "the side nearest the worker"
    );
}

#[test]
fn summary_counts_open_claimed_and_the_oldest() {
    let mut app = app();
    for _ in 0..5 {
        tick(&mut app);
    }
    let first = post(&mut app, spec(JobKind::CleanTile, 5, 5, 1));
    tick(&mut app);
    post(&mut app, spec(JobKind::CleanTile, 6, 5, 1));
    post(&mut app, spec(JobKind::Repair, 7, 5, 1));
    let janitor = worker(&mut app, StaffRole::Janitor, 5, 6);
    tick(&mut app);
    let summary = summary(&app);
    let clean = summary.kind(JobKind::CleanTile);
    assert_eq!((clean.open, clean.claimed), (2, 0));
    let posted = app
        .world()
        .resource::<JobBoard>()
        .job(first)
        .unwrap()
        .posted;
    assert_eq!(clean.oldest_since, Some(posted));
    assert_eq!(summary.kind(JobKind::Repair).open, 1);
    assert_eq!(summary.open(), 3);
    assert_eq!(summary.oldest_since(), Some(posted));
    let now = app.world().resource::<GameClock>().tick;
    assert_eq!(summary.oldest_wait(now), Some(now - posted));
    claim(&mut app, janitor);
    tick(&mut app);
    let clean = summary_of(&app, JobKind::CleanTile);
    assert_eq!((clean.open, clean.claimed), (1, 1));
}

fn summary_of(app: &App, kind: JobKind) -> protocol::jobs::JobKindSummary {
    summary(app).kind(kind)
}

#[test]
fn changing_priority_keeps_progress_and_reorders_claims() {
    let mut app = app();
    let near_low = post(&mut app, spec(JobKind::CleanTile, 11, 10, 1));
    let far_mid = post(&mut app, spec(JobKind::CleanTile, 40, 40, 2));
    let janitor = worker(&mut app, StaffRole::Janitor, 10, 10);
    tick(&mut app);
    // Work a little on the far one, then hand it back.
    let got = claim(&mut app, janitor).unwrap();
    assert_eq!(got.id, far_mid, "higher priority first");
    with_board(&mut app, |board, _| {
        assert!(matches!(
            board.work(far_mid, janitor, 3),
            Work::Progress { done: 3, .. }
        ));
        board.release(far_mid, janitor);
    });
    app.world_mut().get_mut::<Worker>(janitor).unwrap().job = None;
    // Raise the near one past it: it is claimed first now, and the far one
    // keeps the work done on it.
    let version = app.world().resource::<JobBoard>().version();
    with_board(&mut app, |board, _| {
        assert!(board.set_priority(near_low, 5));
        assert_eq!(board.job(near_low).unwrap().spec.priority, 5);
        assert!(
            board.set_priority(near_low, 5),
            "setting the same again is fine"
        );
        assert!(!board.set_priority(JobId(999), 1), "no such job");
    });
    assert!(
        app.world().resource::<JobBoard>().version() > version,
        "idle workers look again"
    );
    let got = claim(&mut app, janitor).unwrap();
    assert_eq!(got.id, near_low);
    // A claimed job can change too, without losing its worker.
    with_board(&mut app, |board, _| {
        assert!(board.set_priority(near_low, 0));
        let job = board.job(near_low).unwrap();
        assert_eq!((job.state, job.worker), (JobState::Claimed, Some(janitor)));
        assert_eq!(board.job(far_mid).unwrap().progress, 3);
        assert_eq!(board.claimable(StaffRole::Janitor), 1);
    });
}

#[test]
fn build_queue_moves_first_and_last_without_interrupting_work() {
    let mut app = app();
    let near = post(&mut app, spec(JobKind::Build, 11, 10, 3));
    let far = post(&mut app, spec(JobKind::Build, 40, 40, 3));
    let tech = worker(&mut app, StaffRole::Technician, 10, 10);
    tick(&mut app);
    with_board(&mut app, |board, nav| {
        board.set_build_order([(far, 1)]);
        let got = board.claim(tech, StaffRole::Technician, TilePos::new(10, 10, 0), nav).unwrap();
        assert_eq!(got.id, far, "first beats proximity");
        board.work(far, tech, 3);
        board.set_build_order([(far, -1)]);
        assert_eq!(board.job(far).unwrap().worker, Some(tech));
        assert_eq!(board.job(far).unwrap().progress, 3);
        board.release(far, tech);
        let got = board.claim(tech, StaffRole::Technician, TilePos::new(10, 10, 0), nav).unwrap();
        assert_eq!(got.id, near, "last goes behind ordinary builds");
        board.release(near, tech);
        board.set_build_order([(near, 2), (far, 3)]);
        assert_eq!(board.claim(tech, StaffRole::Technician, TilePos::new(10, 10, 0), nav).unwrap().id, far,
            "the latest move to first wins");
    });
}
