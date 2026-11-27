//! End to end, headless: on the standard truck stop of `truck_stop.rs`, a
//! drink cabinet worked hard with nobody to look after it is due for
//! maintenance, then breaks; doing the repair job fixes it. With one
//! technician hired, the same cabinet keeps working.

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use sim::SimPlugins;
use sim::build::ObjectIndex;
use sim::jobs::JobBoard;
use sim::protocol::build::BuildCommand;
use sim::protocol::clock::{GameClock, TICKS_PER_DAY};
use sim::protocol::coords::{Rotation, TilePos};
use sim::protocol::defs::GameData;
use sim::protocol::economy::Sold;
use sim::protocol::jobs::{JobId, JobKind, JobState, StaffRole};
use sim::protocol::peons::StaffCommand;
use sim::protocol::wear::{Breakdown, Condition, OutOfOrder, SERVICE_WEAR, WearReport};
use sim::wear::tuning;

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

/// The truck stop of `truck_stop.rs`. Returns the drink cabinet.
fn build_truck_stop(app: &mut App) -> Entity {
    place(app, "landing_pad", 40, 40, 0);
    place(app, "fuel_pump", 52, 43, 0);
    place(app, "fuel_tank", 55, 36, 0);
    place(app, "drink_cabinet", 35, 43, 1);
    place(app, "food_cabinet", 35, 46, 1);
    place(app, "bench", 36, 50, 0);
    app.update();
    let index = app.world().resource::<ObjectIndex>();
    assert_eq!(index.len(), 6, "everything was built");
    index
        .iter()
        .find(|(_, object)| object.def == "drink_cabinet")
        .map(|(entity, _)| entity)
        .unwrap()
}

fn tick(app: &mut App) {
    app.world_mut().run_schedule(FixedUpdate);
}

fn now(app: &App) -> u64 {
    app.world().resource::<GameClock>().tick
}

/// Heavy use on top of the crew's own: a sale every `every` ticks.
fn busy(app: &mut App, cabinet: Entity, every: u64) {
    if now(app).is_multiple_of(every) && app.world().get::<OutOfOrder>(cabinet).is_none() {
        app.world_mut().write_message(Sold {
            buyer: None,
            object: cabinet,
            good: "sludge_fizz".into(),
            units: 1,
            at: TilePos::new(36, 43, 0),
        });
    }
}

fn repair_jobs(app: &App, object: Entity) -> Vec<(JobId, u8, JobState)> {
    let board = app.world().resource::<JobBoard>();
    let mut jobs: Vec<_> = board
        .jobs()
        .filter(|(_, job)| job.spec.kind == JobKind::Repair && job.spec.object == Some(object))
        .map(|(id, job)| (id, job.spec.priority, job.state))
        .collect();
    jobs.sort_by_key(|(id, ..)| *id);
    jobs
}

fn wear(app: &App, object: Entity) -> u8 {
    app.world().get::<Condition>(object).unwrap().wear
}

/// A sale every 40 ticks is 90 a day on top of the crew's.
const EVERY: u64 = 40;

#[test]
fn a_busy_cabinet_breaks_and_the_repair_fixes_it() {
    let mut app = server();
    let cabinet = build_truck_stop(&mut app);
    let mut service_posted = None;
    let mut broke = None;
    while now(&app) < 4 * TICKS_PER_DAY {
        busy(&mut app, cabinet, EVERY);
        tick(&mut app);
        if service_posted.is_none() && !repair_jobs(&app, cabinet).is_empty() {
            service_posted = Some(now(&app));
            assert!(wear(&app, cabinet) >= SERVICE_WEAR);
            assert_eq!(repair_jobs(&app, cabinet)[0].1, tuning::SERVICE_PRIORITY);
        }
        if app.world().get::<OutOfOrder>(cabinet).is_some() {
            broke = Some(now(&app));
            break;
        }
    }
    let day = |tick: Option<u64>| tick.map(|t| t as f64 / TICKS_PER_DAY as f64);
    eprintln!(
        "maintenance due after {:.2?} days, broke after {:.2?} days at wear {}",
        day(service_posted),
        day(broke),
        wear(&app, cabinet)
    );
    let broke = broke.expect("a busy cabinet breaks within a few days");
    let service_posted = service_posted.expect("maintenance was asked for first");
    assert!(service_posted < broke);

    // Why, for the inspector.
    let breakdown = app.world().get::<Breakdown>(cabinet).unwrap().clone();
    let data = app.world().resource::<GameData>();
    eprintln!("the Drink Cabinet {}", breakdown.reason);
    assert!(
        data.breakdowns
            .reasons("drink_cabinet")
            .contains(&breakdown.reason)
    );
    assert_eq!(breakdown.since, broke);

    // One job, now urgent.
    for _ in 0..20 {
        tick(&mut app);
    }
    let jobs = repair_jobs(&app, cabinet);
    assert_eq!(jobs.len(), 1, "{jobs:?}");
    assert_eq!(jobs[0].1, tuning::REPAIR_PRIORITY);
    for _ in 0..tuning::UPDATE_TICKS {
        tick(&mut app);
    }
    let report = app.world().resource::<WearReport>().clone();
    assert!(
        report.broken >= 1 && report.breakdowns_all_time >= 1,
        "{report:?}"
    );

    // The technician's work, done by the test.
    app.world_mut()
        .resource_mut::<JobBoard>()
        .complete(jobs[0].0);
    tick(&mut app);
    tick(&mut app);
    assert!(app.world().get::<OutOfOrder>(cabinet).is_none());
    assert!(app.world().get::<Breakdown>(cabinet).is_none());
    assert!(wear(&app, cabinet) <= tuning::REPAIRED_WEAR as u8);
    assert!(repair_jobs(&app, cabinet).is_empty());
    for _ in 0..tuning::UPDATE_TICKS {
        tick(&mut app);
    }
    let report = app.world().resource::<WearReport>().clone();
    assert_eq!(report.broken, 0);
    assert!(report.repairs_all_time >= 1);
}

#[test]
fn one_technician_keeps_a_small_stop_running() {
    let mut app = server();
    let cabinet = build_truck_stop(&mut app);
    place(&mut app, "staff_locker", 33, 40, 0);
    app.update();
    command(
        &mut app,
        StaffCommand::Hire {
            role: StaffRole::Technician,
        },
    );
    app.update();
    while now(&app) < 4 * TICKS_PER_DAY {
        busy(&mut app, cabinet, EVERY);
        tick(&mut app);
    }
    for _ in 0..tuning::UPDATE_TICKS {
        tick(&mut app);
    }
    let report = app.world().resource::<WearReport>().clone();
    eprintln!("four busy days with a technician: {report:?}");
    assert!(report.repairs_all_time >= 2, "the technician serviced it");
    assert!(
        report.breakdowns_all_time <= 1,
        "and it hardly ever broke: {report:?}"
    );
    assert_eq!(report.broken, 0);
}

/// With only the crew's own shopping, a quiet stop's drink cabinet, left
/// alone, still wears out within a week: its use and age, and the scuttlers
/// that breed in the crew's uncollected litter chewing its cables.
#[test]
fn ordinary_trade_wears_a_cabinet_out_within_a_week() {
    let mut app = server();
    let cabinet = build_truck_stop(&mut app);
    let pump = {
        let index = app.world().resource::<ObjectIndex>();
        index
            .iter()
            .find(|(_, object)| object.def == "fuel_pump")
            .map(|(entity, _)| entity)
            .unwrap()
    };
    let mut broke = None;
    let mut pump_broke = None;
    while now(&app) < 7 * TICKS_PER_DAY && broke.is_none() {
        tick(&mut app);
        if app.world().get::<OutOfOrder>(cabinet).is_some() {
            broke = Some(now(&app));
        }
        if pump_broke.is_none() && app.world().get::<OutOfOrder>(pump).is_some() {
            pump_broke = Some(now(&app));
        }
    }
    let world = app.world();
    let data = world.resource::<GameData>();
    let ledger = world.resource::<sim::protocol::economy::Ledger>();
    let units = |kind| -> u32 {
        ledger
            .all_time
            .goods
            .iter()
            .filter(|g| data.good(&g.good).is_some_and(|good| good.kind == kind))
            .map(|g| g.units_sold)
            .sum()
    };
    let days = |tick: Option<u64>| tick.map(|t| t as f64 / TICKS_PER_DAY as f64);
    let pests = world.resource::<sim::protocol::pests::PestReport>();
    eprintln!(
        "crew alone: {} drinks and {} litres sold; the drink cabinet broke after {:.2?} days, \
         the pump after {:.2?} at wear {}; {} nests of {} scuttlers",
        units(sim::protocol::economy::GoodKind::Drink),
        units(sim::protocol::economy::GoodKind::Fuel),
        days(broke),
        days(pump_broke),
        wear(&app, pump),
        pests.nests,
        pests.population,
    );
    let days = days(broke).expect("it broke within a week");
    assert!(days >= 1.0, "{days:.2} days");
}

/// Fuel sales name the pump, but the fuel comes out of the tank: a day of
/// refuelling wears the tank by the litres drawn, a quarter as fast per
/// litre as the pump, on top of its age.
#[test]
fn the_fuel_tank_wears_with_the_fuel_drawn_from_it() {
    let mut app = server();
    build_truck_stop(&mut app);
    let find = |app: &App, def: &str| {
        let index = app.world().resource::<ObjectIndex>();
        index
            .iter()
            .find(|(_, object)| object.def == def)
            .map(|(entity, _)| entity)
            .unwrap()
    };
    let (tank, pump) = (find(&app, "fuel_tank"), find(&app, "fuel_pump"));
    while now(&app) < TICKS_PER_DAY {
        tick(&mut app);
    }
    let world = app.world();
    let data = world.resource::<GameData>();
    let litres: u32 = world
        .resource::<sim::protocol::economy::Ledger>()
        .all_time
        .goods
        .iter()
        .filter(|g| {
            data.good(&g.good)
                .is_some_and(|good| good.kind == sim::protocol::economy::GoodKind::Fuel)
        })
        .map(|g| g.units_sold)
        .sum();
    let upkeep = |entity| *world.get::<sim::wear::Upkeep>(entity).unwrap();
    let (tank_wear, pump_wear) = (upkeep(tank).wear, upkeep(pump).wear);
    let age = tuning::AGE_WEAR_PER_DAY * upkeep(tank).grime_factor;
    let drawn = litres as f32 / tuning::TANK_LITRES_PER_USE * tuning::USE_WEAR;
    eprintln!(
        "a day of trade: {litres} litres; tank wear {tank_wear:.1} (age {age:.1} + drawn \
         {drawn:.1}), pump wear {pump_wear:.1}"
    );
    assert!(litres >= 400, "ships refuelled: {litres} litres");
    assert!(
        (tank_wear - age - drawn).abs() < 1.0,
        "tank wear {tank_wear} against {age} + {drawn}"
    );
    assert!(pump_wear > tank_wear, "the pump works harder");
}
