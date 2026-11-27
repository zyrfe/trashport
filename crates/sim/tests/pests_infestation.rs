//! End to end, headless: the standard truck stop of `truck_stop.rs`, left
//! filthy for two game days, gets a scuttler infestation that eats stock.
//! Then every posted job is done promptly, as staff would, and the
//! infestation goes.
//!
//! The stop stands on bare sand, which holds litter but no grime (the grime
//! crate sweeps it), so the mess the scuttlers live on is litter by the
//! cabinets, from the test and from the crew's own shopping, and grime on
//! the landing pad.

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use sim::SimPlugins;
use sim::build::ObjectIndex;
use sim::fields::Fields;
use sim::jobs::JobBoard;
use sim::pests::Colony;
use sim::protocol::build::BuildCommand;
use sim::protocol::clock::{GameClock, TICKS_PER_DAY};
use sim::protocol::coords::{Rotation, TilePos, TileRect};
use sim::protocol::economy::{Money, Sold};
use sim::protocol::fields::FieldKind;
use sim::protocol::jobs::{JobKind, JobState};
use sim::protocol::pests::{Nest, PestReport};

const HOUR: u64 = TICKS_PER_DAY / 24;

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

/// The truck stop of `truck_stop.rs`: a landing pad with a pump by its fuel
/// socket, a tank, a drink and a food cabinet and a bench by the crew ramp.
fn build_truck_stop(app: &mut App) -> (Entity, Entity) {
    place(app, "landing_pad", 40, 40, 0);
    place(app, "fuel_pump", 52, 43, 0);
    place(app, "fuel_tank", 55, 36, 0);
    place(app, "drink_cabinet", 35, 43, 1);
    place(app, "food_cabinet", 35, 46, 1);
    place(app, "bench", 36, 50, 0);
    app.update();
    let index = app.world().resource::<ObjectIndex>();
    assert_eq!(index.len(), 6, "everything was built");
    let find = |def: &str| {
        index
            .iter()
            .find(|(_, object)| object.def == def)
            .map(|(entity, _)| entity)
            .unwrap()
    };
    (find("drink_cabinet"), find("food_cabinet"))
}

fn tick(app: &mut App) {
    app.world_mut().run_schedule(FixedUpdate);
}

fn now(app: &App) -> u64 {
    app.world().resource::<GameClock>().tick
}

fn report(app: &App) -> PestReport {
    app.world().resource::<PestReport>().clone()
}

/// An hour of neglect: litter dropped round the cabinets, the pad's grime
/// building up, and a few more sales at each cabinet, whose rubbish lands
/// in front of it because there is no bin.
fn neglect(app: &mut App, hour: u64, shops: (Entity, Entity)) {
    let mut fields = app.world_mut().resource_mut::<Fields>();
    for i in 0..3 {
        let n = (hour * 3 + i) as i32;
        let tile = TilePos::new(33 + n % 5, 41 + (n * 7) % 9, 0);
        fields.add(FieldKind::Litter, tile, 1);
    }
    let pad = TileRect::from_corners(TilePos::new(40, 40, 0), TilePos::new(51, 51, 0));
    for tile in pad.tiles() {
        fields.add(FieldKind::Grime, tile, 4);
    }
    for (shop, front, good) in [
        (shops.0, TilePos::new(36, 43, 0), "sludge_fizz"),
        (shops.1, TilePos::new(36, 46, 0), "grub_roll"),
    ] {
        app.world_mut().write_message(Sold {
            buyer: None,
            object: shop,
            good: good.into(),
            units: 1,
            at: front,
        });
    }
}

/// Finishes every cleaning and pest job open for `delay` ticks, as prompt
/// staff would. Returns how many nests were cleared.
fn do_jobs(app: &mut App, delay: u64) -> u32 {
    let now = now(app);
    let mut board = app.world_mut().resource_mut::<JobBoard>();
    let due: Vec<_> = board
        .jobs()
        .filter(|(_, job)| {
            matches!(
                job.spec.kind,
                JobKind::CleanTile | JobKind::EmptyBin | JobKind::ClearNest
            ) && job.state == JobState::Open
                && now >= job.posted + delay
        })
        .map(|(id, job)| (id, job.spec.kind))
        .collect();
    let mut cleared = 0;
    for (id, kind) in due {
        if board.complete(id) && kind == JobKind::ClearNest {
            cleared += 1;
        }
    }
    cleared
}

fn shelf_units(app: &App, shop: Entity) -> u32 {
    app.world()
        .get::<sim::protocol::economy::Stock>(shop)
        .map_or(0, |stock| stock.slots.iter().map(|slot| slot.units).sum())
}

#[test]
fn a_filthy_truck_stop_gets_scuttlers_and_cleaning_up_gets_rid_of_them() {
    let mut app = server();
    let shops = build_truck_stop(&mut app);

    // Two game days of neglect.
    let mut first_nest = None;
    let mut by_day = Vec::new();
    for hour in 0..48 {
        neglect(&mut app, hour, shops);
        for _ in 0..HOUR {
            tick(&mut app);
        }
        let r = report(&app);
        if first_nest.is_none() && r.nests > 0 {
            first_nest = Some(hour + 1);
        }
        if (hour + 1) % 24 == 0 {
            by_day.push((r.nests, r.population, r.stock_eaten_all_time));
        }
    }
    let r = report(&app);
    eprintln!(
        "neglected: first nest after {first_nest:?} hours; by day (nests, critters, eaten): \
         {by_day:?}; {} discovered; {} units worth {} eaten; shelves now hold {} and {}",
        r.discovered,
        r.stock_eaten_all_time,
        r.value_eaten_all_time,
        shelf_units(&app, shops.0),
        shelf_units(&app, shops.1),
    );
    let first = first_nest.expect("a filthy stop gets pests");
    assert!(first <= 24, "within the first day: {first} hours");
    assert!(r.population >= 20, "a visible infestation: {r:?}");
    assert!(r.discovered >= 1, "someone noticed");
    assert!(r.stock_eaten_all_time >= 8, "it ate stock: {r:?}");
    assert!(r.value_eaten_all_time > Money::ZERO);
    let posted = {
        let board = app.world().resource::<JobBoard>();
        board
            .jobs()
            .filter(|(_, job)| job.spec.kind == JobKind::ClearNest)
            .count()
    };
    assert!(posted >= 1, "discovered nests posted jobs");
    let mut nests = app.world_mut().query::<(&Nest, &Colony)>();
    for (nest, colony) in nests.iter(app.world()) {
        assert_eq!(nest.population, colony.population.round().max(1.0) as u16);
    }

    // Now every job is done half an hour after it is posted, and no more
    // mess is added beyond what the crew drop.
    let start = now(&app);
    let mut cleared = 0;
    let mut gone_at = None;
    while now(&app) < start + 3 * TICKS_PER_DAY {
        tick(&mut app);
        if now(&app).is_multiple_of(10) {
            cleared += do_jobs(&mut app, 75);
        }
        if gone_at.is_none() && now(&app).is_multiple_of(HOUR) && report(&app).nests == 0 {
            gone_at = Some((now(&app) - start) / HOUR);
        }
    }
    let r = report(&app);
    eprintln!(
        "cleaned up: {cleared} nests cleared by jobs, all gone after {gone_at:?} hours; {r:?}"
    );
    assert!(cleared >= 1, "the clearing jobs did the work");
    assert_eq!(r.nests, 0, "no nests left: {r:?}");
    assert_eq!(r.nests_cleared, cleared);
    let eaten = r.stock_eaten_all_time;
    for _ in 0..(TICKS_PER_DAY / 2) {
        tick(&mut app);
        if now(&app).is_multiple_of(10) {
            do_jobs(&mut app, 75);
        }
    }
    let r = report(&app);
    assert_eq!(r.nests, 0, "and none come back while it is kept clean");
    assert_eq!(r.stock_eaten_all_time, eaten);
}

#[test]
fn a_clean_truck_stop_stays_free_of_pests() {
    let mut app = server();
    build_truck_stop(&mut app);
    // Two days of trade with every cleaning job done promptly.
    for _ in 0..(2 * TICKS_PER_DAY) {
        tick(&mut app);
        if now(&app).is_multiple_of(10) {
            do_jobs(&mut app, 75);
        }
    }
    let r = report(&app);
    assert_eq!(r.nests, 0, "{r:?}");
    assert_eq!(r.stock_eaten_all_time, 0);
}
