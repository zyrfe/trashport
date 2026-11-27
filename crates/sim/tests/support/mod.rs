//! Shared scripts for the multi-day balance and repeatability tests: a
//! headless server, real commands, and the standard ports a game grows
//! through (gas station, truck stop, promenade, grand promenade), with the
//! day-by-day books of a run.
//!
//! Each test file that uses it says `mod support;`. Not every file uses
//! every helper.

#![allow(dead_code)]

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use sim::SimPlugins;
use sim::build::ObjectIndex;
use sim::protocol::build::{BuildCommand, FloorId, WallId};
use sim::protocol::clock::GameClock;
use sim::protocol::coords::{Rotation, TilePos, TileRect};
use sim::protocol::defs::GameData;
use sim::protocol::economy::{GoodKind, Ledger, LedgerPeriod, Money, RoomLedger, Wallet};
use sim::protocol::grime::Cleanliness;
use sim::protocol::jobs::StaffRole;
use sim::protocol::peons::{StaffCommand, StaffId, StaffRoster};
use sim::protocol::profile::PortProfile;
use sim::protocol::rooms::{Doorway, Room, RoomCommand, RoomId, RoomStatus, Side, bay_walls};
use sim::protocol::ships::Traffic;
use sim::protocol::wear::OutOfOrder;
use sim::rooms::RoomMap;

pub fn server() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, SimPlugins));
    app.finish();
    app.cleanup();
    app.update();
    app
}

/// Sends one command from the server's own client and runs a frame.
pub fn command<M: Message>(app: &mut App, message: M) {
    app.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message,
    });
    app.update();
}

/// Places an object, asserting it was built.
pub fn place(app: &mut App, def: &str, x: i32, z: i32, turns: u8) {
    assert!(
        try_place(app, def, x, z, turns),
        "{def} at ({x}, {z}) was built"
    );
}

/// Places an object; says whether it was built.
pub fn try_place(app: &mut App, def: &str, x: i32, z: i32, turns: u8) -> bool {
    let before = app.world().resource::<ObjectIndex>().len();
    command(
        app,
        BuildCommand::PlaceObject {
            def: def.into(),
            origin: TilePos::new(x, z, 0),
            rotation: Rotation::quarter_turns(turns),
        },
    );
    app.world().resource::<ObjectIndex>().len() > before
}

pub fn rect(x0: i32, z0: i32, x1: i32, z1: i32) -> TileRect {
    TileRect::from_corners(TilePos::new(x0, z0, 0), TilePos::new(x1, z1, 0))
}

/// Hires one staff member of `role` and returns their id, if hired.
pub fn hire(app: &mut App, role: StaffRole) -> Option<StaffId> {
    let before = app.world().resource::<StaffRoster>().staff.len();
    command(app, StaffCommand::Hire { role });
    // The roster is published by the peons' tick; read the payroll's last id.
    let mut query = app.world_mut().query::<&sim::peons::Staff>();
    let world = app.world();
    let hired = query.iter(world).count() > before;
    hired
        .then(|| query.iter(world).map(|staff| staff.id).max())
        .flatten()
}

/// Puts a clerk or cook to work in `room`.
pub fn assign(app: &mut App, staff: StaffId, room: RoomId) {
    command(app, StaffCommand::Assign { staff, room });
}

/// The room at a tile.
pub fn room_at(app: &App, x: i32, z: i32) -> RoomId {
    app.world()
        .resource::<RoomMap>()
        .at(TilePos::new(x, z, 0))
        .unwrap_or_else(|| panic!("a room at ({x}, {z})"))
}

pub fn designate(app: &mut App, kind: &str, rect: TileRect) {
    command(
        app,
        RoomCommand::Designate {
            rect,
            kind: kind.into(),
            name: None,
        },
    );
}

/// One tick, then a frame: with no player the game is paused, so the frame
/// runs no ticks of its own, only what a frame does around them (rooms
/// follow their staff and objects in `PostUpdate`).
pub fn step(app: &mut App) {
    app.world_mut().run_schedule(FixedUpdate);
    app.update();
}

// ---------------------------------------------------------------------------
// The standard ports

/// A pad, a pump by its fuel socket, a tank and a drink cabinet by the
/// crew ramp. The layout of `truck_stop.rs`.
pub fn gas_station(app: &mut App) {
    place(app, "landing_pad", 40, 40, 0);
    place(app, "fuel_pump", 52, 43, 0);
    place(app, "fuel_tank", 55, 36, 0);
    place(app, "drink_cabinet", 35, 43, 1);
}

/// The gas station plus a food cabinet, a bench, a bin and a janitor.
pub fn truck_stop(app: &mut App) {
    gas_station(app);
    place(app, "food_cabinet", 35, 46, 1);
    place(app, "bench", 36, 50, 0);
    place(app, "trash_bin", 37, 41, 0);
    hire(app, StaffRole::Janitor);
}

/// The truck stop with nobody to clean it.
pub fn truck_stop_unstaffed(app: &mut App) {
    gas_station(app);
    place(app, "food_cabinet", 35, 46, 1);
    place(app, "bench", 36, 50, 0);
    place(app, "trash_bin", 37, 41, 0);
}

/// The concourse and the north row of bays shared by both promenades: two
/// pads with pumps and a tank, and a concourse running west from the first
/// pad's crew ramp with open-fronted bays on its north side facing onto it
/// (a shop, a diner, a snack bar, a lounge) and an enclosed restroom. The
/// snack bar does the cabinets' work, so there are no loose ones. The diner
/// and snack bar have a bin each, where their customers eat.
fn promenade_row(app: &mut App) {
    place(app, "landing_pad", 40, 40, 0);
    place(app, "fuel_pump", 52, 43, 0);
    place(app, "fuel_tank", 55, 36, 0);
    place(app, "landing_pad", 40, 56, 0);
    place(app, "fuel_pump", 52, 59, 0);
    command(
        app,
        BuildCommand::PlaceFloor {
            rect: rect(10, 38, 39, 49),
            floor: FloorId(1),
        },
    );
    let restroom = rect(34, 40, 37, 43);
    for wall in bay_walls(
        restroom,
        WallId(1),
        &[],
        Some(Doorway {
            side: Side::South,
            offset: 1,
            width: 1,
        }),
    ) {
        command(app, wall);
    }
    for (kind, bay) in [
        ("shop", rect(12, 38, 16, 43)),
        ("diner", rect(17, 38, 23, 43)),
        ("snack_bar", rect(24, 38, 27, 43)),
        ("lounge", rect(28, 38, 32, 43)),
        ("restroom", restroom),
    ] {
        designate(app, kind, bay);
    }
    // Shop: a counter near the front, shelves and a rack at the back.
    place(app, "service_counter", 13, 41, 0);
    place(app, "shop_shelf", 12, 38, 0);
    place(app, "shop_shelf", 15, 38, 0);
    place(app, "display_rack", 12, 40, 0);
    place(app, "sign_shop", 16, 41, 0);
    // Diner: grill at the back, counter, two tables, a plant.
    place(app, "grill_unit", 17, 38, 0);
    place(app, "service_counter", 18, 41, 0);
    place(app, "table_set", 20, 38, 0);
    place(app, "table_set", 20, 41, 0);
    place(app, "planter", 23, 38, 0);
    place(app, "trash_bin", 23, 41, 0);
    // Snack bar: cabinets at the back, a counter in front, a bin.
    place(app, "drink_cabinet", 24, 38, 0);
    place(app, "food_cabinet", 26, 38, 0);
    place(app, "service_counter", 25, 41, 0);
    place(app, "trash_bin", 24, 42, 0);
    // Lounge: a sofa, a bench, a plant and a jukebox.
    place(app, "sofa", 28, 38, 0);
    place(app, "bench", 31, 38, 0);
    place(app, "planter", 32, 41, 0);
    place(app, "jukebox", 30, 41, 0);
    // Restroom: two toilets along the back, a sink.
    place(app, "toilet_stall", 34, 40, 0);
    place(app, "toilet_stall", 35, 40, 0);
    place(app, "sink_unit", 37, 41, 0);
    // Bins along the concourse.
    place(app, "trash_bin", 20, 47, 0);
    place(app, "trash_bin", 32, 47, 0);
}

/// Money a later port has saved up to build with, put in by the script.
pub const PROMENADE_SAVINGS: Money = Money::credits(25_000);
pub const GRAND_SAVINGS: Money = Money::credits(60_000);

/// A small promenade: [`promenade_row`], staffed with a cook, two clerks
/// and three janitors (and a technician from day 1, by the run).
pub fn promenade(app: &mut App) {
    app.world_mut().resource_mut::<Wallet>().balance += PROMENADE_SAVINGS;
    promenade_row(app);
    for role in [
        StaffRole::Janitor,
        StaffRole::Janitor,
        StaffRole::Janitor,
        StaffRole::Cook,
        StaffRole::Clerk,
        StaffRole::Clerk,
    ] {
        hire(app, role);
    }
}

/// The promenade built but with its bays unstaffed: no cook or clerks, so
/// the diner, snack bar and shop never open. Janitors as usual.
pub fn promenade_unstaffed(app: &mut App) {
    app.world_mut().resource_mut::<Wallet>().balance += PROMENADE_SAVINGS;
    promenade_row(app);
    for _ in 0..3 {
        hire(app, StaffRole::Janitor);
    }
}

/// The promenade with its bays staffed but nobody to clean.
pub fn promenade_no_janitor(app: &mut App) {
    app.world_mut().resource_mut::<Wallet>().balance += PROMENADE_SAVINGS;
    promenade_row(app);
    for role in [StaffRole::Cook, StaffRole::Clerk, StaffRole::Clerk] {
        hire(app, role);
    }
}

/// A grand promenade: the promenade's north row, a third pad and a second
/// tank, and a south row across a wider concourse with a big diner (two
/// grills, two counters, four tables), a second snack bar, a bigger shop,
/// a second restroom and a staff room. Staffed with three cooks, five
/// clerks and four janitors (and two technicians from day 1, by the run).
pub fn grand_promenade(app: &mut App) {
    app.world_mut().resource_mut::<Wallet>().balance += GRAND_SAVINGS;
    promenade_row(app);
    place(app, "landing_pad", 40, 72, 0);
    place(app, "fuel_pump", 52, 75, 0);
    place(app, "fuel_tank", 55, 52, 0);
    // The concourse widens south, to a second row of bays facing north.
    command(
        app,
        BuildCommand::PlaceFloor {
            rect: rect(10, 50, 39, 61),
            floor: FloorId(1),
        },
    );
    let restroom = rect(34, 56, 37, 59);
    for wall in bay_walls(
        restroom,
        WallId(1),
        &[],
        Some(Doorway {
            side: Side::North,
            offset: 1,
            width: 1,
        }),
    ) {
        command(app, wall);
    }
    for (kind, bay) in [
        ("diner", rect(12, 56, 20, 61)),
        ("snack_bar", rect(21, 56, 24, 61)),
        ("shop", rect(25, 56, 30, 61)),
        ("staff_room", rect(31, 56, 33, 61)),
        ("restroom", restroom),
    ] {
        designate(app, kind, bay);
    }
    // Big diner: two grills at the back, two counters, four tables. The
    // south row mirrors the north: backs at z 61, fronts facing north.
    place(app, "grill_unit", 12, 61, 2);
    place(app, "grill_unit", 14, 61, 2);
    place(app, "service_counter", 12, 58, 2);
    place(app, "service_counter", 15, 58, 2);
    place(app, "table_set", 17, 60, 0);
    place(app, "table_set", 19, 60, 0);
    place(app, "table_set", 17, 57, 0);
    place(app, "table_set", 19, 57, 0);
    place(app, "sign_food", 16, 61, 0);
    place(app, "trash_bin", 20, 56, 0);
    // Second snack bar.
    place(app, "drink_cabinet", 21, 61, 2);
    place(app, "food_cabinet", 23, 61, 2);
    place(app, "service_counter", 22, 58, 2);
    place(app, "bar_stool", 21, 57, 0);
    place(app, "trash_bin", 24, 57, 0);
    // Bigger shop: three shelves and two racks.
    place(app, "shop_shelf", 25, 61, 2);
    place(app, "shop_shelf", 27, 61, 2);
    place(app, "display_rack", 29, 61, 2);
    place(app, "display_rack", 30, 61, 2);
    place(app, "shop_shelf", 29, 58, 2);
    place(app, "service_counter", 26, 58, 2);
    place(app, "sign_shop", 25, 56, 0);
    // Staff room.
    place(app, "staff_locker", 31, 61, 2);
    place(app, "sofa", 32, 61, 2);
    // Second restroom.
    place(app, "toilet_stall", 34, 59, 2);
    place(app, "toilet_stall", 35, 59, 2);
    place(app, "sink_unit", 37, 58, 2);
    place(app, "trash_bin", 20, 53, 0);
    place(app, "trash_bin", 32, 53, 0);
    for role in [
        StaffRole::Janitor,
        StaffRole::Janitor,
        StaffRole::Janitor,
        StaffRole::Janitor,
        StaffRole::Cook,
        StaffRole::Cook,
        StaffRole::Cook,
        StaffRole::Clerk,
        StaffRole::Clerk,
        StaffRole::Clerk,
        StaffRole::Clerk,
    ] {
        hire(app, role);
    }
    // A clerk on the big diner's front counter, so its cooks only cook.
    if let Some(clerk) = hire(app, StaffRole::Clerk) {
        let diner = room_at(app, 12, 56);
        assign(app, clerk, diner);
    }
}

// ---------------------------------------------------------------------------
// Runs

/// One row of the table: a finished day.
#[derive(Clone, Debug, PartialEq)]
pub struct Day {
    pub day: u64,
    pub period: LedgerPeriod,
    pub landed: u32,
    pub turned_away: u32,
    pub passengers: u32,
    pub broken: usize,
    pub cleanliness: u8,
    pub reputation: f32,
    pub class: u8,
    pub appeal: f32,
    pub traffic_multiplier: f32,
}

pub struct Run {
    pub label: String,
    pub days: Vec<Day>,
    /// The wallet before the script built anything, plus what the script
    /// put in, so the books still balance.
    pub start: Money,
    pub wallet: Money,
    pub ledger: Ledger,
    pub traffic: Traffic,
    /// Every room's name, kind and state, and its books.
    pub rooms: Vec<(String, String, RoomLedger)>,
    /// What was spent setting the port up before the first tick: building,
    /// rooms and hiring.
    pub setup: Money,
    pub staff: usize,
    /// What happened in the rooms.
    pub life: sim::peons::life::LifeStats,
    /// Why reputation is what it is, at the end.
    pub reputation_terms: Vec<sim::protocol::profile::ReputationTerm>,
}

/// A port: a label, a script that builds it, and when technicians are
/// hired (the day, and how many).
#[derive(Clone, Copy)]
pub struct Port {
    pub label: &'static str,
    pub build: fn(&mut App),
    pub technicians: Option<(u64, usize)>,
}

pub const GAS_STATION: Port = Port {
    label: "gas station",
    build: gas_station,
    technicians: Some((4, 1)),
};
pub const TRUCK_STOP: Port = Port {
    label: "truck stop",
    build: truck_stop,
    technicians: Some((4, 1)),
};
pub const PROMENADE: Port = Port {
    label: "promenade",
    build: promenade,
    technicians: Some((1, 1)),
};
pub const GRAND_PROMENADE: Port = Port {
    label: "grand promenade",
    build: grand_promenade,
    technicians: Some((1, 2)),
};

/// The gas station with nobody to mend it: no technician, ever.
pub const GAS_STATION_NO_TECHNICIAN: Port = Port {
    label: "gas station, no technician",
    build: gas_station,
    technicians: None,
};
/// The truck stop with no janitor (a technician from day 4 as usual).
pub const TRUCK_STOP_NO_JANITOR: Port = Port {
    label: "truck stop, no janitor",
    build: truck_stop_unstaffed,
    technicians: Some((4, 1)),
};
/// The promenade with its bays built and nobody to serve in them.
pub const PROMENADE_UNSTAFFED: Port = Port {
    label: "promenade, unstaffed bays",
    build: promenade_unstaffed,
    technicians: Some((1, 1)),
};
/// The promenade with its bays staffed and nobody to clean.
pub const PROMENADE_NO_JANITOR: Port = Port {
    label: "promenade, no janitors",
    build: promenade_no_janitor,
    technicians: Some((1, 1)),
};

/// Runs `port` for `days` game days and returns the books.
pub fn run(port: Port, days: u64) -> Run {
    run_with(port, days, |_, _| {})
}

/// As [`run`], with every random source mixed with `seed`: the same game
/// with different luck. Seed 0 is the usual game.
pub fn run_seeded(port: Port, days: u64, seed: u64) -> Run {
    run_inner(port, days, seed, |_, _| {})
}

/// As [`run`], calling `each` after every tick.
pub fn run_with(port: Port, days: u64, each: impl FnMut(&mut App, u64)) -> Run {
    run_inner(port, days, 0, each)
}

fn run_inner(port: Port, days: u64, seed: u64, mut each: impl FnMut(&mut App, u64)) -> Run {
    let mut app = server();
    if seed != 0 {
        let world = app.world_mut();
        world.insert_resource(sim::ships::ShipRng::with_seed(seed));
        world.insert_resource(sim::peons::PeonRng::with_seed(seed));
        world.insert_resource(sim::peons::staff::StaffRng::with_seed(seed));
        world.insert_resource(sim::wear::WearRng::with_seed(seed));
        world.insert_resource(sim::pests::PestRng::with_seed(seed));
    }
    let start = app.world().resource::<Wallet>().balance;
    (port.build)(&mut app);
    let ledger = app.world().resource::<Ledger>().all_time.clone();
    let start = start + (app.world().resource::<Wallet>().balance - start - ledger.net_cash());
    let setup = ledger.building - ledger.refunds + ledger.rooms + ledger.hiring;
    let mut rows = Vec::new();
    let mut seen = Traffic::default();
    let mut hired_technicians = false;
    loop {
        step(&mut app);
        let clock = app.world().resource::<GameClock>().clone();
        each(&mut app, clock.tick);
        if let Some((day, count)) = port.technicians
            && !hired_technicians
            && clock.day() >= day
        {
            for _ in 0..count {
                hire(&mut app, StaffRole::Technician);
            }
            hired_technicians = true;
        }
        // A new day has begun: yesterday is finished.
        let ledger = app.world().resource::<Ledger>();
        if ledger.day as usize == rows.len() + 2 {
            let traffic = app.world().resource::<Traffic>().clone();
            let mut broken = app.world_mut().query_filtered::<(), With<OutOfOrder>>();
            let broken = broken.iter(app.world()).count();
            let world = app.world();
            let profile = world.resource::<PortProfile>();
            rows.push(Day {
                day: world.resource::<Ledger>().day - 1,
                period: world.resource::<Ledger>().yesterday.clone(),
                landed: traffic.landed - seen.landed,
                turned_away: traffic.turned_away - seen.turned_away,
                passengers: traffic.passengers - seen.passengers,
                broken,
                cleanliness: world
                    .get_resource::<Cleanliness>()
                    .map_or(100, |c| c.rating),
                reputation: profile.reputation,
                class: profile.class.0,
                appeal: profile.appeal,
                traffic_multiplier: profile.traffic_multiplier,
            });
            seen = traffic;
            if rows.len() as u64 >= days {
                break;
            }
        }
    }
    finish(port.label, app, rows, start, setup)
}

fn finish(label: &str, mut app: App, days: Vec<Day>, start: Money, setup: Money) -> Run {
    let world = app.world_mut();
    let mut rooms = world.query::<(&Room, &RoomLedger, &RoomStatus)>();
    let mut rooms: Vec<(u32, String, String, RoomLedger)> = rooms
        .iter(world)
        .map(|(room, books, status)| {
            let state = if status.working {
                "working".to_owned()
            } else {
                status
                    .problems
                    .iter()
                    .map(|p| p.message())
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            (
                room.id.0,
                format!("{} ({state})", room.name),
                room.kind.clone(),
                books.clone(),
            )
        })
        .collect();
    rooms.sort_by_key(|(id, ..)| *id);
    Run {
        label: label.to_owned(),
        days,
        start,
        wallet: world.resource::<Wallet>().balance,
        ledger: world.resource::<Ledger>().clone(),
        traffic: world.resource::<Traffic>().clone(),
        rooms: rooms
            .into_iter()
            .map(|(_, name, kind, books)| (name, kind, books))
            .collect(),
        setup,
        staff: world.resource::<StaffRoster>().staff.len(),
        life: world.resource::<sim::peons::life::RoomLife>().stats.clone(),
        reputation_terms: world.resource::<PortProfile>().reputation_terms.clone(),
    }
}

/// Operating profit a day over the days after the first, which carries the
/// opening rush of stocking.
pub fn daily_profit(run: &Run) -> Money {
    let days = &run.days[1.min(run.days.len())..];
    Money(
        days.iter()
            .map(|d| d.period.operating_profit().0)
            .sum::<i64>()
            / days.len().max(1) as i64,
    )
}

/// Days of operating profit (after day one) it takes to earn back what the
/// port cost to set up beyond the gas station's kit: `extra` credits.
pub fn payback_days(run: &Run, extra: Money, over: Money) -> f64 {
    let gain = daily_profit(run) - over;
    if gain <= Money::ZERO {
        f64::INFINITY
    } else {
        extra.0 as f64 / gain.0 as f64
    }
}

/// Revenue by kind of good over the run.
pub fn revenue_by_kind(run: &Run, kinds: &[GoodKind]) -> Money {
    let data = sim::content::load_game_data(&sim::content::find_assets_root().unwrap()).unwrap();
    good_revenue(&run.ledger.all_time, &data, kinds)
}

pub fn good_revenue(period: &LedgerPeriod, data: &GameData, kinds: &[GoodKind]) -> Money {
    period
        .goods
        .iter()
        .filter(|g| data.good(&g.good).is_some_and(|d| kinds.contains(&d.kind)))
        .map(|g| g.revenue)
        .sum()
}

/// Prints the day-by-day table and the summary of a run, and checks every
/// credit is in the books.
pub fn report(run: &Run) {
    eprintln!("{}:", run.label);
    eprintln!(
        "  day class  rep clean broke  ships away pass |   revenue  gross pr     fees    wages \
         spoilage | op profit  net cash"
    );
    for d in &run.days {
        let p = &d.period;
        eprintln!(
            "  {:>3} {:>5} {:>4.0} {:>5} {:>5} {:>6} {:>4} {:>4} | {:>9} {:>9} {:>8} {:>8} {:>8} | {:>9} {:>9}",
            d.day,
            d.class,
            d.reputation,
            d.cleanliness,
            d.broken,
            d.landed,
            d.turned_away,
            d.passengers,
            p.revenue().whole(),
            p.gross_profit().whole(),
            p.landing_fees.whole(),
            p.wages.whole(),
            p.spoilage().whole(),
            p.operating_profit().whole(),
            p.net_cash().whole(),
        );
    }
    if let Some(last) = run.days.last() {
        eprintln!(
            "  appeal {:.1}, traffic x{:.2} at the end",
            last.appeal, last.traffic_multiplier
        );
    }
    for term in &run.reputation_terms {
        eprintln!(
            "    reputation {:<14} {:>+6.1} ({})",
            term.signal.label(),
            term.points,
            term.detail
        );
    }
    let all = &run.ledger.all_time;
    let days = run.days.len().max(1) as i64;
    eprintln!(
        "  all: {} landed ({} after circling), {} turned away, {} recalled, {} crew and {} \
         passengers left behind; {} passengers; revenue {} (fuel {}, cabinets {}, meals {}, \
         retail {}), fees {}; wages {} ({} a day, {} staff); operating profit {} ({} a day, \
         {} a day after day 1); set-up {}; wallet {} -> {}",
        run.traffic.landed,
        run.traffic.held,
        run.traffic.turned_away,
        run.traffic.recalled,
        run.traffic.crew_left_behind,
        run.traffic.passengers_left_behind,
        run.traffic.passengers,
        all.revenue().whole(),
        revenue_by_kind(run, &[GoodKind::Fuel]).whole(),
        revenue_by_kind(run, &[GoodKind::Drink, GoodKind::Food]).whole(),
        revenue_by_kind(run, &[GoodKind::Meal]).whole(),
        revenue_by_kind(run, &[GoodKind::Retail]).whole(),
        all.landing_fees.whole(),
        all.wages.whole(),
        Money(all.wages.0 / days).whole(),
        run.staff,
        all.operating_profit().whole(),
        Money(all.operating_profit().0 / days).whole(),
        daily_profit(run).whole(),
        run.setup.whole(),
        run.start.whole(),
        run.wallet.whole(),
    );
    for good in &all.goods {
        eprintln!(
            "    {:<16} {:>6} sold {:>4} refused {:>4} eaten  revenue {:>9}",
            good.good,
            good.units_sold,
            good.refused,
            good.spoiled,
            good.revenue.whole()
        );
    }
    for (room, kind, books) in &run.rooms {
        let p = &books.all_time;
        eprintln!(
            "    {:<44} {:<10} revenue {:>8}  gross {:>8}  wages {:>7}  profit {:>8}  {} customers",
            room,
            kind,
            p.revenue.whole(),
            p.gross_profit().whole(),
            p.wages.whole(),
            p.profit().whole(),
            p.customers
        );
    }
    let stats = &run.life;
    for (kind, counts) in &stats.by_kind {
        let kind = if kind.is_empty() {
            "(loose)"
        } else {
            kind.as_str()
        };
        eprintln!(
            "    {kind:<12} visits {:>5} served {:>5}",
            counts.visits, counts.served
        );
    }
    eprintln!(
        "    meals ordered {} cooked {} served {} eaten seated {} standing {}; snacks seated {}; \
         browses {}; toilets {}; seats {}; plays {}; boarded {}, satisfaction {:.0}",
        stats.meals_ordered,
        stats.meals_cooked,
        stats.meals_served,
        stats.meals_eaten_seated,
        stats.meals_eaten_standing,
        stats.snacks_seated,
        stats.browses,
        stats.toilet_uses,
        stats.seat_uses,
        stats.plays,
        stats.boarded,
        stats.average_satisfaction().unwrap_or(0.0),
    );
    let mut gave_up: Vec<_> = stats.gave_up.iter().collect();
    gave_up.sort_by_key(|(_, count)| std::cmp::Reverse(**count));
    for ((kind, why), count) in gave_up.iter().take(8) {
        eprintln!("    gave up at {kind:?}: {why} x{count}");
    }
    assert_eq!(
        run.wallet - run.start,
        all.net_cash(),
        "every credit is in the books"
    );
}

/// Days to run, from `DAYS`, or `default`.
pub fn days_or(default: u64) -> u64 {
    std::env::var("DAYS")
        .ok()
        .and_then(|d| d.parse().ok())
        .unwrap_or(default)
}
