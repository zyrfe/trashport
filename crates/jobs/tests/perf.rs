//! Ten thousand open jobs on the default site, with walled rooms some of
//! which are sealed. Checks that claims pick what a full scan would pick, and
//! times posting, the reachability pass and claiming.
//!
//! Timings are asserted in release mode only:
//!
//! ```text
//! cargo test -p jobs --release --test perf -- --nocapture
//! ```

use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy_replicon::prelude::{ClientId, FromClient};
use jobs::{JobBoard, JobsPlugin, Worker, job_distance, stand_tile};
use nav::NavGrid;
use protocol::build::{BuildCommand, WallId};
use protocol::clock::GameClock;
use protocol::coords::{TilePos, Vertex, WallRun};
use protocol::jobs::{JobId, JobKind, JobSpec, StaffRole};

const JOBS: usize = 10_000;
const WORKERS: usize = 20;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: i32) -> i32 {
        (self.next() % n.max(1) as u64) as i32
    }
}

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

fn wall(app: &mut App, a: (i32, i32), b: (i32, i32)) {
    app.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message: BuildCommand::PlaceWalls {
            run: WallRun::between(Vertex::new(a.0, a.1, 0), Vertex::new(b.0, b.1, 0)),
            wall: WallId(1),
        },
    });
}

/// What a full scan of the board would give `at`: the highest effective
/// priority it can reach, then the nearest, then the oldest id.
fn brute_force(board: &JobBoard, nav: &NavGrid, role: StaffRole, at: TilePos) -> Option<JobId> {
    let now = board.now();
    board
        .jobs()
        .filter(|(_, job)| {
            job.state == protocol::jobs::JobState::Open
                && !job.parked
                && job.spec.kind.role() == role
                && stand_tile(nav, job.spec.tile, at).is_some()
        })
        .map(|(id, job)| {
            (
                std::cmp::Reverse(job.effective_priority(now)),
                job_distance(at, job.spec.tile),
                id,
            )
        })
        .min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)))
        .map(|(.., id)| id)
}

#[test]
fn ten_thousand_open_jobs() {
    let mut app = app();
    let (w, d) = app.world().resource::<NavGrid>().size().into_xz();
    let mut rng = Rng(0x0b5e55ed);
    // Rooms, a quarter of them sealed.
    for i in 0..24 {
        let (x, z) = (4 + rng.below(w - 30), 4 + rng.below(d - 30));
        let (rw, rd) = (6 + rng.below(16), 6 + rng.below(16));
        if i % 4 == 0 {
            wall(&mut app, (x, z), (x + rw, z));
        } else {
            // A door gap at the start of the north wall.
            wall(&mut app, (x + 1, z), (x + rw, z));
        }
        wall(&mut app, (x, z + rd), (x + rw, z + rd));
        wall(&mut app, (x, z), (x, z + rd));
        wall(&mut app, (x + rw, z), (x + rw, z + rd));
    }
    app.update();
    let workers: Vec<(Entity, TilePos)> = (0..WORKERS)
        .map(|_| {
            let nav = app.world().resource::<NavGrid>();
            let tile = loop {
                let t = TilePos::new(rng.below(w), rng.below(d), 0);
                if nav.is_walkable(t) && nav.reachable(t, TilePos::new(0, 0, 0)) {
                    break t;
                }
            };
            let entity = app
                .world_mut()
                .spawn(Worker::new(StaffRole::Janitor, tile))
                .id();
            (entity, tile)
        })
        .collect();

    let kinds = [JobKind::CleanTile, JobKind::EmptyBin, JobKind::ClearNest];
    let mut posting = Duration::ZERO;
    for batch in 0..10 {
        // Some time passes while the mess builds up.
        app.world_mut().resource_mut::<GameClock>().tick = batch * 150;
        let mut board = app.world_mut().resource_mut::<JobBoard>();
        board.set_now(batch * 150);
        let started = Instant::now();
        for i in 0..JOBS / 10 {
            let tile = TilePos::new(rng.below(w), rng.below(d), 0);
            board.post(JobSpec {
                kind: kinds[i % kinds.len()],
                tile,
                object: None,
                work: 30,
                priority: rng.below(4) as u8,
            });
        }
        posting += started.elapsed();
    }

    let started = Instant::now();
    app.world_mut().run_schedule(FixedUpdate);
    let first_pass = started.elapsed();
    let parked = app
        .world()
        .resource::<JobBoard>()
        .jobs()
        .filter(|(_, job)| job.parked)
        .count();
    assert!(parked > 0, "some jobs are in sealed rooms");
    assert!(parked < JOBS / 4);

    // The best of a hundred quiet ticks, so a busy machine does not count.
    let quiet_ticks = (0..100)
        .map(|_| {
            let started = Instant::now();
            app.world_mut().run_schedule(FixedUpdate);
            started.elapsed()
        })
        .min()
        .unwrap();

    // Each worker claims in turn, round after round, checked against a
    // full scan every time.
    let mut claim_times = Vec::new();
    let mut claimed = 0;
    app.world_mut()
        .resource_scope(|world, mut board: Mut<JobBoard>| {
            let nav = world.resource::<NavGrid>();
            for _round in 0..25 {
                for &(entity, tile) in &workers {
                    let expected = brute_force(&board, nav, StaffRole::Janitor, tile);
                    let started = Instant::now();
                    let got = board.claim(entity, StaffRole::Janitor, tile, nav);
                    claim_times.push(started.elapsed());
                    assert_eq!(got.map(|c| c.id), expected);
                    if let Some(claim) = got {
                        claimed += 1;
                        let done = board.work(claim.id, entity, claim.spec.work);
                        assert_eq!(done, jobs::Work::Finished);
                    }
                }
            }
        });
    assert_eq!(claimed, WORKERS * 25);
    claim_times.sort();
    let total: Duration = claim_times.iter().sum();
    let mean = total / claim_times.len() as u32;
    let worst = *claim_times.last().unwrap();
    let median = claim_times[claim_times.len() / 2];
    let p90 = claim_times[claim_times.len() * 9 / 10];

    // The map changes: parked jobs are retried, once.
    wall(&mut app, (1, 1), (2, 1));
    app.update();
    let started = Instant::now();
    app.world_mut().run_schedule(FixedUpdate);
    let retry = started.elapsed();

    eprintln!(
        "{JOBS} jobs, {WORKERS} workers, {parked} parked: posting {posting:?}, first pass \
         {first_pass:?}, quiet tick {quiet_ticks:?}, claim mean {mean:?} median {median:?} p90 \
         {p90:?} worst {worst:?}, retry after a map change {retry:?}"
    );
    // Budgets are generous: the machine may be busy with other work. A
    // full scan of the board per claim costs well over a millisecond.
    if !cfg!(debug_assertions) {
        assert!(posting < Duration::from_millis(100), "posting {posting:?}");
        assert!(first_pass < Duration::from_millis(50), "first pass {first_pass:?}");
        assert!(quiet_ticks < Duration::from_millis(1), "quiet tick {quiet_ticks:?}");
        assert!(median < Duration::from_micros(250), "claim median {median:?}");
        assert!(p90 < Duration::from_millis(1), "claim p90 {p90:?}");
        assert!(retry < Duration::from_millis(30), "retry {retry:?}");
    }
}

trait IntoXz {
    fn into_xz(self) -> (i32, i32);
}

impl IntoXz for (i32, i32, u8) {
    fn into_xz(self) -> (i32, i32) {
        (self.0, self.1)
    }
}
