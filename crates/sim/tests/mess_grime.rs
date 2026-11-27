//! End to end, headless: the truck stop from `truck_stop.rs`, on a concrete
//! apron and with one bin, runs for a game day. Left alone it ends dirty;
//! with every cleaning job done promptly it ends clean.

use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy_replicon::prelude::*;
use sim::SimPlugins;
use sim::build::ObjectIndex;
use sim::fields::{FieldSyncStats, Fields};
use sim::grime::CleaningJobs;
use sim::jobs::JobBoard;
use sim::protocol::build::{BuildCommand, FloorId};
use sim::protocol::clock::{GameClock, TICKS_PER_DAY};
use sim::protocol::coords::{Rotation, TilePos, TileRect};
use sim::protocol::defs::GameData;
use sim::protocol::economy::{GoodKind, Ledger, Money, Wallet};
use sim::protocol::fields::FieldKind;
use sim::protocol::grime::{Bin, Cleanliness, GrimeStage};
use sim::protocol::jobs::{JobKind, JobState, StaffRole};
use sim::protocol::peons::StaffCommand;
use sim::protocol::players::{Player, PlayerId};
use sim::protocol::ships::Traffic;

fn server() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, SimPlugins));
    app.finish();
    app.cleanup();
    app.update();
    app
}

fn command<M: Message>(app: &mut App, message: M) {
    app.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message,
    });
}

fn place(app: &mut App, def: &str, x: i32, z: i32, turns: u8) {
    command(
        app,
        BuildCommand::PlaceObject {
            def: def.into(),
            origin: TilePos::new(x, z, 0),
            rotation: Rotation::quarter_turns(turns),
        },
    );
}

/// The truck stop of `truck_stop.rs` (pad, pump, tank, two cabinets and a
/// bench by the crew ramp), standing on a concrete apron between the ramp
/// and the shops, with a bin by the cabinets.
fn build_truck_stop(app: &mut App) {
    command(
        app,
        BuildCommand::PlaceFloor {
            rect: TileRect::from_corners(TilePos::new(32, 38, 0), TilePos::new(39, 53, 0)),
            floor: FloorId(1),
        },
    );
    place(app, "landing_pad", 40, 40, 0);
    place(app, "fuel_pump", 52, 43, 0);
    place(app, "fuel_tank", 55, 36, 0);
    place(app, "drink_cabinet", 35, 43, 1);
    place(app, "food_cabinet", 35, 46, 1);
    place(app, "bench", 36, 50, 0);
    place(app, "trash_bin", 34, 45, 0);
    app.update();
    assert_eq!(
        app.world().resource::<ObjectIndex>().len(),
        7,
        "everything was built"
    );
}

#[derive(Debug)]
struct Outcome {
    cleanliness: Cleanliness,
    /// Tiles by grime stage, clean first.
    stages: [u32; 4],
    max_grime: u8,
    litter: u64,
    /// Littered tiles with no cleaning job waiting for them.
    forgotten_litter: u32,
    /// Encrusted tiles.
    encrusted: u32,
    bin: Bin,
    open_cleaning: usize,
    /// An emptying job is posted for the bin.
    bin_job: bool,
    jobs_done: u64,
    sold: u32,
    landed: u32,
}

/// How the stop is looked after during [`run_day`].
#[derive(Clone, Copy, Debug)]
enum Care {
    /// Nobody cleans.
    None,
    /// Every cleaning job is finished this many ticks after it was posted,
    /// as if a janitor had done it.
    Prompt(u64),
    /// One janitor is hired at a locker on the apron.
    Janitor,
}

/// Runs a game day.
fn run_day(care: Care) -> Outcome {
    let mut app = server();
    build_truck_stop(&mut app);
    if let Care::Janitor = care {
        place(&mut app, "staff_locker", 33, 39, 0);
        app.update();
        // The locker and the hire, so the stop can still stock its tank.
        app.world_mut().resource_mut::<Wallet>().balance += Money::credits(350);
        command(
            &mut app,
            StaffCommand::Hire {
                role: StaffRole::Janitor,
            },
        );
        app.update();
    }
    let staff_delay = match care {
        Care::Prompt(delay) => Some(delay),
        _ => None,
    };
    let mut jobs_done = 0;
    for _ in 0..TICKS_PER_DAY {
        app.world_mut().run_schedule(FixedUpdate);
        let Some(delay) = staff_delay else {
            continue;
        };
        let now = app.world().resource::<GameClock>().tick;
        let mut board = app.world_mut().resource_mut::<JobBoard>();
        let due: Vec<_> = board
            .jobs()
            .filter(|(_, job)| {
                matches!(job.spec.kind, JobKind::CleanTile | JobKind::EmptyBin)
                    && job.state == JobState::Open
                    && now >= job.posted + delay
            })
            .map(|(id, _)| id)
            .collect();
        for id in due {
            jobs_done += board.complete(id) as u64;
        }
    }
    // Let the last summary refresh.
    for _ in 0..sim::grime::tuning::SUMMARY_TICKS {
        app.world_mut().run_schedule(FixedUpdate);
    }
    let world = app.world_mut();
    let fields = world.resource::<Fields>();
    let mut stages = [0u32; 4];
    for (_, grime) in fields.nonzero(FieldKind::Grime) {
        stages[GrimeStage::of(grime).index() as usize] += 1;
    }
    let max_grime = fields
        .nonzero(FieldKind::Grime)
        .map(|(_, g)| g)
        .max()
        .unwrap_or(0);
    let litter = fields.total(FieldKind::Litter);
    let cleaning = world.resource::<CleaningJobs>();
    let board = world.resource::<JobBoard>();
    let forgotten_litter = fields
        .nonzero(FieldKind::Litter)
        .filter(|&(tile, _)| {
            cleaning.tile(tile).is_none() && board.open_job(JobKind::CleanTile, tile).is_none()
        })
        .count() as u32;
    let encrusted = world.resource::<Cleanliness>().encrusted_tiles;
    let mut bins = world.query::<&Bin>();
    let bin = *bins.single(world).expect("one bin");
    Outcome {
        cleanliness: world.resource::<Cleanliness>().clone(),
        stages,
        max_grime,
        litter,
        forgotten_litter,
        encrusted,
        bin,
        open_cleaning: world.resource::<CleaningJobs>().len(),
        bin_job: !world.resource::<CleaningJobs>().bins.is_empty(),
        jobs_done: jobs_done.max(world.resource::<JobBoard>().done()),
        sold: shop_units(world),
        landed: world.resource::<Traffic>().landed,
    }
}

/// Drinks and snacks sold, not fuel.
fn shop_units(world: &World) -> u32 {
    let data = world.resource::<GameData>();
    world
        .resource::<Ledger>()
        .all_time
        .goods
        .iter()
        .filter(|g| data.good(&g.good).is_some_and(|d| d.kind != GoodKind::Fuel))
        .map(|g| g.units_sold)
        .sum()
}

fn report(label: &str, o: &Outcome) {
    let c = &o.cleanliness;
    eprintln!(
        "{label}: rating {} ({}); {} ships, {} drinks and snacks sold; {} surface tiles: \
         {} dusty, {} grimy, {} filthy (max grime {}); {} litter on {} tiles; bin {}/{}; \
         {} cleaning jobs open, {} done",
        c.rating,
        c.label(),
        o.landed,
        o.sold,
        c.surface_tiles,
        o.stages[1],
        o.stages[2],
        o.stages[3],
        o.max_grime,
        o.litter,
        c.littered_tiles,
        o.bin.fill,
        o.bin.capacity,
        o.open_cleaning,
        o.jobs_done,
    );
}

#[test]
fn a_day_with_no_janitor_leaves_the_stop_dirty() {
    let o = run_day(Care::None);
    report("no staff", &o);
    let c = &o.cleanliness;
    // A dirty port puts ships off, so fewer come than to a clean one.
    assert!(o.landed >= 3, "a busy day: {} ships", o.landed);
    // One day in, the pad and the apron are stained where crews walk and
    // ships blast it, not yet grimy: the wind takes a little off the bare
    // pad, and it takes days of neglect to make it filthy.
    assert!(
        c.dusty_tiles >= 20,
        "stained floors: {} dusty or worse",
        c.dusty_tiles
    );
    assert!(
        o.max_grime >= 60,
        "worst where the crews walk: {}",
        o.max_grime
    );
    assert!(
        o.bin.fill >= sim::grime::tuning::EMPTY_BIN_AT && o.bin_job,
        "the bin wants emptying: {}",
        o.bin.fill
    );
    assert!(o.litter >= 3, "litter on the ground: {}", o.litter);
    assert!(o.open_cleaning >= 10, "jobs wait: {}", o.open_cleaning);
    assert!(c.rating < 75, "rating {}", c.rating);
    assert_eq!(c.litter as u64, o.litter);
}

#[test]
fn a_day_with_every_job_done_promptly_ends_clean() {
    let o = run_day(Care::Prompt(30));
    report("jobs done", &o);
    let c = &o.cleanliness;
    assert!(o.landed >= 4);
    assert!(o.jobs_done >= 12, "there was work: {}", o.jobs_done);
    assert_eq!(o.stages[2] + o.stages[3], 0, "nothing grimy");
    // What litter is left was dropped in the last minutes, and has a job.
    assert_eq!(o.forgotten_litter, 0, "litter picked up");
    assert!(o.litter <= 6, "litter picked up: {}", o.litter);
    assert!(!o.bin.is_full(), "the bin was emptied");
    assert_eq!(o.encrusted, 0);
    // Tidy or better. Faint grime fades, so the faint rings of exhaust on
    // the pad climb to the cleaning threshold more slowly and end the day
    // dusty, waiting for it, rather than mopped: about 60 pad tiles at 40
    // to 59, which is most of what the rating loses.
    assert!(c.rating >= 85, "rating {}", c.rating);
}

#[test]
fn one_janitor_keeps_the_stop_clean() {
    let o = run_day(Care::Janitor);
    report("one janitor", &o);
    let c = &o.cleanliness;
    assert!(o.landed >= 4);
    assert!(o.jobs_done >= 12, "the janitor worked: {}", o.jobs_done);
    assert!(c.rating >= 80, "rating {}", c.rating);
    assert!(o.stages[3] == 0, "nothing filthy");
    assert_eq!(o.encrusted, 0, "nothing left long enough to encrust");
}

/// The truck stop run on real frames, as a game runs it, so the fields'
/// replication pass runs: what a day of mess costs on the wire.
#[test]
fn a_day_of_mess_is_cheap_to_replicate() {
    let mut app = server();
    build_truck_stop(&mut app);
    // 100 ms frames at 1x: one tick a frame.
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        100,
    )));
    app.world_mut().spawn(Player {
        id: PlayerId(1),
        color: PlayerId(1).color(),
        net_id: 0,
    });
    let mut frames = 0u64;
    while app.world().resource::<GameClock>().tick < TICKS_PER_DAY {
        app.update();
        frames += 1;
        assert!(frames < TICKS_PER_DAY * 2);
    }
    let stats = app.world().resource::<FieldSyncStats>().clone();
    let seconds = frames as f64 / 10.0;
    let per_second = stats.bytes as f64 / seconds;
    eprintln!(
        "a day of mess on the wire: {} passes, {} whole chunks, {} diffs of {} tiles, {} bytes \
         in {seconds:.0} s: {per_second:.1} B/s per client",
        stats.passes, stats.snapshots, stats.diffs, stats.tiles, stats.bytes
    );
    assert!(stats.passes as f64 <= seconds * 4.0 + 1.0, "rate-limited");
    assert!(stats.bytes > 0);
    assert!(per_second < 200.0, "{per_second:.1} B/s");
}
