//! The same seed gives the same game, tick for tick.
//!
//! The standard promenade (two pads, five bays, seven staff) is run from a
//! new game more than once: twice one after the other in this process, and
//! once more in a fresh app on another thread, where every hash map is
//! seeded differently. The wallet, the ledger, the traffic counts, every
//! room's books, every stock and every peon's position, needs and doings
//! must be identical at the end of every game day, and a digest of the
//! peons taken every few ticks pins down the first tick that differs if
//! they are not.
//!
//! Also checked: the simulation tick has no pair of systems that touch the
//! same data in an undefined order, the other way runs stop repeating.
//!
//! ```text
//! cargo test -p sim --test determinism -- --nocapture
//! ```

mod support;

use std::hash::{DefaultHasher, Hash, Hasher};

use bevy::ecs::schedule::{LogLevel, ScheduleBuildSettings, ScheduleLabel};
use bevy::prelude::*;
use sim::SimPlugins;
use sim::build::{ObjectIndex, ObjectKey};
use sim::peons::Brain;
use sim::protocol::clock::{GameClock, TICKS_PER_DAY};
use sim::protocol::economy::{Ledger, Money, RoomLedger, Stock, Wallet};
use sim::protocol::grime::Cleanliness;
use sim::protocol::jobs::JobSummary;
use sim::protocol::peons::{Peon, PeonMotion, PeonStatus};
use sim::protocol::profile::PortProfile;
use sim::protocol::rooms::Room;
use sim::protocol::ships::{Ship, Traffic};
use sim::ships::Visit;
use support::*;

/// Everything compared between runs at the end of a day.
#[derive(Debug, PartialEq)]
struct Snapshot {
    tick: u64,
    wallet: Money,
    ledger: Ledger,
    traffic: Traffic,
    rooms: Vec<(u32, RoomLedger)>,
    stocks: Vec<(Option<ObjectKey>, Stock)>,
    peons: Vec<(u64, String, String, Option<u64>, [u32; 3], PeonStatus)>,
    ships: Vec<(u64, Ship)>,
    reputation: u32,
    cleanliness: Option<Cleanliness>,
    jobs: Option<JobSummary>,
}

fn snapshot(app: &mut App) -> Snapshot {
    let world = app.world_mut();
    let mut rooms: Vec<(u32, RoomLedger)> = world
        .query::<(&Room, &RoomLedger)>()
        .iter(world)
        .map(|(room, books)| (room.id.0, books.clone()))
        .collect();
    rooms.sort_by_key(|(id, _)| *id);
    // Keyed by what does not depend on entity ids: where objects stand,
    // and the order peons and ships came in.
    let mut stocks: Vec<(Option<ObjectKey>, Stock)> = world
        .query::<(Entity, &Stock)>()
        .iter(world)
        .map(|(entity, stock)| (world.resource::<ObjectIndex>().key(entity), stock.clone()))
        .collect();
    stocks.sort_by_key(|(key, _)| *key);
    let ship_serial = |world: &World, ship: Entity| world.get::<Visit>(ship).map(|v| v.serial);
    let mut peons: Vec<(u64, String, String, Option<u64>, [u32; 3], PeonStatus)> = world
        .query::<(&Peon, &Brain, &PeonMotion, &PeonStatus)>()
        .iter(world)
        .map(|(peon, brain, motion, status)| {
            let pos = motion.pos.to_array().map(f32::to_bits);
            let ship = peon.role.ship().and_then(|ship| ship_serial(world, ship));
            (
                brain.serial,
                peon.species.clone(),
                peon.name.clone(),
                ship,
                pos,
                *status,
            )
        })
        .collect();
    peons.sort_by_key(|(serial, ..)| *serial);
    let mut ships: Vec<(u64, Ship)> = world
        .query::<(&Visit, &Ship)>()
        .iter(world)
        .map(|(visit, ship)| {
            let mut ship = ship.clone();
            // The pad is named by entity; where it stands is in `berth`.
            ship.pad = Entity::PLACEHOLDER;
            (visit.serial, ship)
        })
        .collect();
    ships.sort_by_key(|(serial, _)| *serial);
    Snapshot {
        tick: world.resource::<GameClock>().tick,
        wallet: world.resource::<Wallet>().balance,
        ledger: world.resource::<Ledger>().clone(),
        traffic: world.resource::<Traffic>().clone(),
        rooms,
        stocks,
        peons,
        ships,
        reputation: world.resource::<PortProfile>().reputation.to_bits(),
        cleanliness: world.get_resource::<Cleanliness>().cloned(),
        jobs: world.get_resource::<JobSummary>().cloned(),
    }
}

/// A digest of every peon's position and doings, and the wallet.
fn digest(app: &mut App) -> u64 {
    let world = app.world_mut();
    let mut peons: Vec<(u64, [u32; 3], u8, u8)> = world
        .query::<(&Brain, &PeonMotion, &PeonStatus)>()
        .iter(world)
        .map(|(brain, motion, status)| {
            (
                brain.serial,
                motion.pos.to_array().map(f32::to_bits),
                status.activity as u8,
                status.satisfaction,
            )
        })
        .collect();
    peons.sort();
    let mut hasher = DefaultHasher::new();
    peons.hash(&mut hasher);
    world.resource::<Wallet>().balance.0.hash(&mut hasher);
    hasher.finish()
}

/// How often the digest is taken, in ticks.
const DIGEST_TICKS: u64 = 10;

struct Trace {
    /// A snapshot at the end of each day, and one at the end of the run.
    snapshots: Vec<Snapshot>,
    digests: Vec<(u64, u64)>,
}

/// Runs the standard promenade from a new game for `ticks` ticks, a frame
/// after every tick.
fn trace(ticks: u64) -> Trace {
    trace_paced(ticks, 1, false)
}

/// Runs the standard promenade.
fn standard_promenade(app: &mut App) {
    promenade(app);
    hire(app, sim::protocol::jobs::StaffRole::Technician);
}

/// As [`trace`], with `per_frame` ticks between frames, as a game at that
/// speed runs. With `shuffle`, a spare entity is spawned now and then and
/// some despawned again, so every entity the game spawns after gets a
/// different id from the plain run's.
fn trace_paced(ticks: u64, per_frame: u64, shuffle: bool) -> Trace {
    trace_port(standard_promenade, ticks, per_frame, shuffle)
}

/// As [`trace_paced`], for the port `build` builds.
fn trace_port(build: fn(&mut App), ticks: u64, per_frame: u64, shuffle: bool) -> Trace {
    let mut app = server();
    build(&mut app);
    let mut snapshots = Vec::new();
    let mut digests = Vec::new();
    let mut spare = Vec::new();
    loop {
        app.world_mut().run_schedule(bevy::app::FixedUpdate);
        let tick = app.world().resource::<GameClock>().tick;
        if shuffle && tick.is_multiple_of(7) {
            spare.push(app.world_mut().spawn_empty().id());
            if tick.is_multiple_of(21)
                && let Some(entity) = spare.pop()
            {
                app.world_mut().despawn(entity);
            }
        }
        if tick.is_multiple_of(per_frame) {
            app.update();
        }
        if tick.is_multiple_of(DIGEST_TICKS) {
            digests.push((tick, digest(&mut app)));
        }
        if tick.is_multiple_of(TICKS_PER_DAY) || tick >= ticks {
            snapshots.push(snapshot(&mut app));
        }
        if tick >= ticks {
            break;
        }
    }
    Trace { snapshots, digests }
}

fn assert_same(a: &Trace, b: &Trace, what: &str) {
    if let Some(((tick, _), _)) = a.digests.iter().zip(&b.digests).find(|(x, y)| x != y) {
        if let Some((x, y)) = a.snapshots.iter().zip(&b.snapshots).find(|(x, y)| x != y) {
            if x.wallet != y.wallet {
                eprintln!("wallets differ: {} vs {}", x.wallet, y.wallet);
            }
            if x.traffic != y.traffic {
                eprintln!("traffic differs:\n{:?}\n{:?}", x.traffic, y.traffic);
            }
            for (p, q) in x.peons.iter().zip(&y.peons) {
                if p != q {
                    eprintln!("first peon to differ:\n{p:?}\n{q:?}");
                    break;
                }
            }
        }
        panic!("{what}: the runs part ways by tick {tick}");
    }
    assert_eq!(a.digests.len(), b.digests.len(), "{what}: same length");
    assert_eq!(a.snapshots.len(), b.snapshots.len(), "{what}: same days");
    for (x, y) in a.snapshots.iter().zip(&b.snapshots) {
        if x != y {
            let parts = [
                ("wallet", x.wallet == y.wallet),
                ("ledger", x.ledger == y.ledger),
                ("traffic", x.traffic == y.traffic),
                ("room books", x.rooms == y.rooms),
                ("stocks", x.stocks == y.stocks),
                ("peons", x.peons == y.peons),
                ("ships", x.ships == y.ships),
                ("reputation", x.reputation == y.reputation),
                ("cleanliness", x.cleanliness == y.cleanliness),
                ("jobs", x.jobs == y.jobs),
            ];
            let differ: Vec<&str> = parts
                .iter()
                .filter(|(_, same)| !same)
                .map(|(name, _)| *name)
                .collect();
            for (p, q) in x.peons.iter().zip(&y.peons) {
                if p != q {
                    eprintln!("first peon to differ:\n{p:?}\n{q:?}");
                    break;
                }
            }
            panic!("{what}: at tick {} these differ: {differ:?}", x.tick);
        }
    }
}

fn repeat(ticks: u64) {
    let started = std::time::Instant::now();
    // A fresh app on another thread, alongside two one after the other on
    // this one.
    let other = std::thread::spawn(move || trace(ticks));
    let first = trace(ticks);
    let second = trace(ticks);
    let third = other.join().expect("the run on another thread finished");
    let last = first.snapshots.last().expect("a snapshot");
    eprintln!(
        "{} ticks three times in {:.1} s: {} landed, {} passengers, wallet {}, {} peons, {} \
         digests compared",
        ticks,
        started.elapsed().as_secs_f64(),
        last.traffic.landed,
        last.traffic.passengers,
        last.wallet,
        last.peons.len(),
        first.digests.len()
    );
    assert!(last.traffic.landed > 0, "ships came");
    assert!(!last.peons.is_empty(), "people about");
    assert_same(&first, &second, "two runs in one process");
    assert_same(&first, &third, "a run on another thread");
}

/// Two game days of the promenade, three times: ships, crews, passengers
/// on a layover, staff and every room at work, the day's payroll and the
/// ledger's page turning. About fifteen seconds in a debug build.
#[test]
fn the_promenade_repeats_over_two_days() {
    repeat(TICKS_PER_DAY * 2);
}

/// Every system of the simulation tick, and of the frame that applies
/// commands, that touches data another one also touches runs in a set
/// order. Bevy runs unordered systems in whatever order its threads get to
/// them, so any such pair would make runs part ways.
#[test]
fn the_tick_has_no_unordered_conflicts() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, SimPlugins));
    app.finish();
    app.cleanup();
    for label in [FixedUpdate.intern(), Update.intern()] {
        let world = app.world_mut();
        let mut schedule = world
            .resource_mut::<Schedules>()
            .remove(label)
            .expect("the schedule");
        schedule.set_build_settings(ScheduleBuildSettings {
            ambiguity_detection: LogLevel::Error,
            ..default()
        });
        let error = schedule
            .initialize(world)
            .err()
            .map(|error| error.to_string(schedule.graph(), world));
        assert!(error.is_none(), "{label:?}: {}", error.unwrap_or_default());
    }
}

/// Neither the pace of frames (three ticks to a frame, as at 3x) nor the
/// entity ids the game's own entities get (other entities spawned and
/// despawned between ticks, as replication does on its own clock) changes
/// the game: nothing in the simulation breaks a tie or takes a turn by
/// entity id.
#[test]
fn neither_frame_pace_nor_entity_ids_change_the_game() {
    let plain = trace_paced(3000, 1, false);
    let other = trace_paced(3000, 3, true);
    assert_same(&plain, &other, "three ticks a frame, other entity ids");
}

/// The same for a gas station left alone for six days, long enough for its
/// pump to wear out and break and for pests to move in: breakdowns, nests
/// and what they eat do not go by entity id either.
#[test]
fn wear_and_pests_do_not_go_by_entity_ids() {
    let other = std::thread::spawn(|| trace_port(gas_station, TICKS_PER_DAY * 6, 3, true));
    let plain = trace_port(gas_station, TICKS_PER_DAY * 6, 1, false);
    let other = other.join().expect("the other run finished");
    let last = plain.snapshots.last().unwrap();
    eprintln!(
        "six days alone: {} ships found no fuel, {} units eaten by pests",
        last.traffic.no_fuel,
        last.ledger.all_time.units_spoiled()
    );
    assert!(last.ledger.all_time.units_spoiled() > 0, "pests came");
    assert_same(&plain, &other, "a gas station, other entity ids");
}
