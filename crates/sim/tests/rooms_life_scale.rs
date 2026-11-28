//! Scale: 500 passengers ashore at once on a long promenade, headless.
//!
//! Five sets of bays (diner, snack bar, shop, restroom, lounge) and a staff
//! room line a concourse 180 tiles long, built with real commands and fully
//! staffed: a cook and a clerk in every diner, so the cook only cooks, and a
//! clerk in every shop and snack bar. 125 groups of four passengers come
//! ashore at five ramps along it, then the server runs while they use the
//! rooms. Reports the cost of a simulation tick (the whole `FixedUpdate`,
//! every system) while 450 or more are ashore, and checks the diners serve
//! most of the customers who choose them: a busy lunch, not a queue.
//!
//! Ignored by default. Run in release:
//!
//! ```text
//! cargo test --release -p sim --test rooms_life_scale -- --ignored --nocapture
//! ```

use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use sim::SimPlugins;
use sim::build::ObjectIndex;
use sim::content::Pose;
use sim::peons::life::RoomLife;
use sim::peons::{SpawnPassengers, Task};
use sim::protocol::build::{BuildCommand, FloorId, WallId};
use sim::protocol::clock::GameClock;
use sim::protocol::coords::{Rotation, TilePos, TileRect};
use sim::protocol::economy::{Money, Stock, Wallet};
use sim::protocol::jobs::StaffRole;
use sim::protocol::peons::{Peon, PeonRole, StaffCommand, StaffRoster};
use sim::protocol::rooms::{Doorway, RoomCommand, Side, bay_walls};
use sim::rooms::Rooms;

fn command<M: Message>(app: &mut App, message: M) {
    app.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message,
    });
    app.update();
}

fn rect(x0: i32, z0: i32, x1: i32, z1: i32) -> TileRect {
    TileRect::from_corners(TilePos::new(x0, z0, 0), TilePos::new(x1, z1, 0))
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
    assert!(
        app.world()
            .resource::<ObjectIndex>()
            .top_at(TilePos::new(x, z, 0))
            .is_some(),
        "{def} at ({x}, {z})"
    );
}

fn bay(app: &mut App, kind: &str, rect: TileRect, door: Option<Doorway>) {
    command(
        app,
        BuildCommand::PlaceFloor {
            rect,
            floor: FloorId(2),
        },
    );
    let open: &[Side] = if door.is_some() { &[] } else { &[Side::South] };
    for wall in bay_walls(rect, WallId(1), open, door) {
        command(app, wall);
    }
    command(
        app,
        RoomCommand::Designate {
            rect,
            kind: kind.into(),
            name: None,
        },
    );
}

/// One set of bays starting at `x`, fronts on the concourse at z 40.
/// Returns the x after it.
fn bays(app: &mut App, x: i32) -> i32 {
    // Diner, 8 wide.
    bay(app, "diner", rect(x, 32, x + 7, 39), None);
    place(app, "grill_unit", x, 32, 0);
    place(app, "service_counter", x + 1, 36, 0);
    place(app, "table_set", x + 4, 33, 0);
    place(app, "table_set", x + 4, 37, 0);
    place(app, "planter", x + 7, 32, 0);
    place(app, "trash_bin", x + 7, 36, 0);
    let x = x + 9;
    // Snack bar, 4 wide.
    bay(app, "snack_bar", rect(x, 34, x + 3, 39), None);
    place(app, "drink_cabinet", x, 34, 0);
    place(app, "food_cabinet", x + 2, 34, 0);
    place(app, "service_counter", x + 1, 37, 0);
    place(app, "bar_stool", x + 3, 37, 0);
    // Behind the counter, out of the clerk's way in.
    place(app, "trash_bin", x + 3, 36, 0);
    let x = x + 5;
    // Shop, 5 wide.
    bay(app, "shop", rect(x, 34, x + 4, 39), None);
    place(app, "shop_shelf", x, 34, 0);
    place(app, "shop_shelf", x + 3, 34, 0);
    place(app, "display_rack", x, 36, 0);
    place(app, "service_counter", x + 2, 37, 0);
    let x = x + 6;
    // Restroom, 4 by 4, walled with a door.
    let door = Doorway {
        side: Side::South,
        offset: 1,
        width: 1,
    };
    bay(app, "restroom", rect(x, 36, x + 3, 39), Some(door));
    place(app, "toilet_stall", x, 36, 0);
    place(app, "toilet_stall", x + 2, 36, 0);
    place(app, "sink_unit", x + 3, 38, 3);
    let x = x + 5;
    // Lounge, 5 wide.
    bay(app, "lounge", rect(x, 34, x + 4, 39), None);
    place(app, "sofa", x, 34, 0);
    place(app, "bench", x + 3, 34, 0);
    place(app, "arcade_cabinet", x + 4, 37, 3);
    place(app, "jukebox", x, 37, 1);
    place(app, "planter", x + 2, 38, 0);
    x + 6
}

fn tick(app: &mut App) {
    app.world_mut().run_schedule(FixedUpdate);
}

#[test]
#[ignore = "scale test: run in release with --ignored"]
fn five_hundred_passengers_on_a_promenade() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, SimPlugins));
    app.finish();
    app.cleanup();
    app.update();
    app.world_mut().resource_mut::<Wallet>().balance = Money::credits(10_000_000);

    command(
        &mut app,
        BuildCommand::PlaceFloor {
            rect: rect(4, 40, 186, 47),
            floor: FloorId(1),
        },
    );
    let mut x = 6;
    let mut diners = Vec::new();
    for _ in 0..5 {
        diners.push(TilePos::new(x, 32, 0));
        x = bays(&mut app, x);
    }
    bay(&mut app, "staff_room", rect(x, 36, x + 3, 39), None);
    place(&mut app, "staff_locker", x, 36, 0);
    place(&mut app, "sofa", x + 2, 36, 0);
    for bin_x in (10..180).step_by(15) {
        place(&mut app, "trash_bin", bin_x, 46, 0);
    }
    {
        let mut stocks = app.world_mut().query::<&mut Stock>();
        for mut stock in stocks.iter_mut(app.world_mut()) {
            for slot in &mut stock.slots {
                slot.units = slot.capacity;
            }
        }
    }
    let staff = [
        (StaffRole::Cook, 5),
        (StaffRole::Clerk, 10),
        (StaffRole::Janitor, 8),
    ];
    for (role, count) in staff {
        for _ in 0..count {
            command(&mut app, StaffCommand::Hire { role });
        }
    }
    // A clerk on each diner's counter.
    for &tile in &diners {
        command(&mut app, StaffCommand::Hire { role: StaffRole::Clerk });
        let clerk = app
            .world()
            .resource::<StaffRoster>()
            .staff
            .last()
            .map(|entry| entry.id);
        let mut query = app.world_mut().query::<&sim::peons::Staff>();
        let id = query
            .iter(app.world())
            .map(|staff| staff.id)
            .max()
            .or(clerk)
            .expect("hired");
        let room = app
            .world()
            .resource::<sim::rooms::RoomMap>()
            .at(tile)
            .expect("a diner");
        command(&mut app, StaffCommand::Assign { staff: id, room });
    }
    for _ in 0..200 {
        tick(&mut app);
        if app.world().resource::<GameClock>().tick.is_multiple_of(5) {
            app.update();
        }
    }
    let rooms = app.world().resource::<Rooms>();
    let working = rooms.iter().filter(|r| r.is_working()).count();
    eprintln!("{} rooms, {working} working", rooms.len());
    assert!(working >= 20, "the promenade works");

    // 125 groups of four at five ramps along the concourse, over 250 ticks.
    let ship = app.world_mut().spawn_empty().id();
    let ramps = [20.5, 55.5, 90.5, 125.5, 160.5];
    let mut groups = 0;
    let mut times = Vec::new();
    let mut peon_times = Vec::new();
    let mut ashore_max = 0;
    let started = Instant::now();
    for t in 0..1800u64 {
        if groups < 125 && t.is_multiple_of(2) {
            let now = app.world().resource::<GameClock>().tick;
            app.world_mut().trigger(SpawnPassengers {
                ship,
                ramp: Pose::new(Vec3::new(ramps[groups % ramps.len()], 0.0, 45.5), 0.0),
                count: 4,
                until: now + 1400,
            });
            groups += 1;
        }
        let peons_before = app.world().resource::<RoomLife>().stats.tick_time;
        let start = Instant::now();
        tick(&mut app);
        let spent = start.elapsed();
        let peons_spent = app.world().resource::<RoomLife>().stats.tick_time - peons_before;
        if t.is_multiple_of(5) {
            app.update();
        }
        let mut peons = app.world_mut().query::<&Peon>();
        let ashore = peons
            .iter(app.world())
            .filter(|p| matches!(p.role, PeonRole::Passenger { .. }))
            .count();
        ashore_max = ashore_max.max(ashore);
        if ashore >= 450 {
            times.push(spent);
            peon_times.push(peons_spent);
        }
    }
    let wall = started.elapsed();
    assert!(ashore_max >= 480, "{ashore_max} ashore at most");
    assert!(!times.is_empty());
    times.sort();
    let total: Duration = times.iter().sum();
    let mean = total / times.len() as u32;
    let p50 = times[times.len() / 2];
    let p95 = times[times.len() * 95 / 100];
    let worst = *times.last().unwrap();
    let mut visits = app.world_mut().query::<&sim::peons::Brain>();
    let in_rooms = visits
        .iter(app.world())
        .filter(|b| matches!(b.task, Task::Visit { .. }))
        .count();
    eprintln!(
        "scale: {ashore_max} passengers ashore at most; {} ticks with 450+ ashore",
        times.len()
    );
    eprintln!(
        "  tick (whole FixedUpdate): mean {:.2} ms, median {:.2} ms, p95 {:.2} ms, worst {:.2} ms",
        mean.as_secs_f64() * 1e3,
        p50.as_secs_f64() * 1e3,
        p95.as_secs_f64() * 1e3,
        worst.as_secs_f64() * 1e3
    );
    peon_times.sort();
    let peon_total: Duration = peon_times.iter().sum();
    let peon_mean = peon_total / peon_times.len() as u32;
    eprintln!(
        "  of which the peons' tick: mean {:.2} ms, median {:.2} ms, p95 {:.2} ms, worst {:.2} ms",
        peon_mean.as_secs_f64() * 1e3,
        peon_times[peon_times.len() / 2].as_secs_f64() * 1e3,
        peon_times[peon_times.len() * 95 / 100].as_secs_f64() * 1e3,
        peon_times.last().unwrap().as_secs_f64() * 1e3
    );
    let stats = &app.world().resource::<RoomLife>().stats;
    eprintln!(
        "  {} plans, {:.2} ms each on average",
        stats.plans,
        stats.plan_time.as_secs_f64() * 1e3 / stats.plans.max(1) as f64
    );
    eprintln!("  1800 ticks took {:.1} s of wall time", wall.as_secs_f64());
    let life = app.world().resource::<RoomLife>();
    let stats = &life.stats;
    for (kind, counts) in &stats.by_kind {
        eprintln!(
            "  {kind:<12} visits {:>5} served {:>5}",
            counts.visits, counts.served
        );
    }
    eprintln!(
        "  meals {} cooked, {} eaten seated; toilets {}; plays {}; {in_rooms} in rooms at the end",
        stats.meals_cooked, stats.meals_eaten_seated, stats.toilet_uses, stats.plays
    );
    for ((kind, why), count) in &stats.gave_up {
        eprintln!("  gave up at {kind:?}: {why} x{count}");
    }
    for (feeling, count) in sim::peons::needs::Feeling::ALL.iter().zip(stats.felt) {
        if count > 0 {
            eprintln!("  boarded visitors felt {feeling:?} x{count}");
        }
    }
    eprintln!(
        "  meals ordered {}, cooked {}, served {}, abandoned {}",
        stats.meals_ordered, stats.meals_cooked, stats.meals_served, stats.meals_abandoned
    );
    assert!(mean < Duration::from_millis(100), "a tick costs {mean:?}");
    // A well-staffed diner serves most of those who choose it: of the
    // visits that have ended, most ended with a meal, and nearly all of
    // those of customers who would pay its prices. (A crowd this thick
    // leaves litter faster than the bins take it, and disgusted customers
    // find the menu dear: a cleaning problem, not the kitchen's.)
    let diner = stats.kind("diner");
    let gave_up = |why: Option<&str>| -> u32 {
        stats
            .gave_up
            .iter()
            .filter(|((kind, reason), _)| kind == "diner" && why.is_none_or(|w| w == reason))
            .map(|(_, count)| *count)
            .sum()
    };
    let ended = diner.served + gave_up(None);
    let willing = ended - gave_up(Some("Too expensive!"));
    eprintln!(
        "  diners: {} visits, {ended} ended, {} served, {willing} willing to pay",
        diner.visits, diner.served
    );
    assert!(diner.served * 2 > ended, "served {} of {ended} ended visits", diner.served);
    assert!(
        diner.served * 4 >= willing * 3,
        "served {} of {willing} willing customers",
        diner.served
    );
    assert!(stats.meals_cooked >= 100, "{} meals", stats.meals_cooked);
    // Saving this crowd: the capture holds up the tick; encoding,
    // compressing and writing happen on another thread in a game.
    let started = Instant::now();
    let info = sim::save::save_info(app.world_mut(), None);
    let snapshot = sim::save::capture(app.world_mut(), info);
    let capture = started.elapsed();
    let bytes = snapshot.encode().expect("saved");
    let total = started.elapsed();
    let file = sim::save::format::read_file(&bytes).expect("the save reads");
    let raw: usize = file.sections.iter().map(|s| s.data.len()).sum();
    let load_started = Instant::now();
    let mut loaded = App::new();
    loaded.add_plugins((MinimalPlugins, SimPlugins));
    loaded.insert_resource(sim::save::PendingLoad::new(file, "the scale port"));
    loaded.finish();
    loaded.cleanup();
    loaded.update();
    let peons_loaded = loaded
        .world_mut()
        .query::<&Peon>()
        .iter(loaded.world())
        .count();
    eprintln!(
        "  save: capture {:.1} ms, capture to bytes {:.0} ms, {} KB ({} KB before \
         compression); load and first frame {:.0} ms, {peons_loaded} peons back",
        capture.as_secs_f64() * 1000.0,
        total.as_secs_f64() * 1000.0,
        bytes.len() / 1024,
        raw / 1024,
        load_started.elapsed().as_secs_f64() * 1000.0
    );
}
