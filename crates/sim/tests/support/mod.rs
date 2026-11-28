//! Shared scripts for the multi-day balance and repeatability tests: a
//! headless server, real commands, and the standard ports a game grows
//! through (gas station, truck stop, promenade, grand promenade), with the
//! day-by-day books of a run.
//!
//! Each test file that uses it says `mod support;`. Not every file uses
//! every helper.

#![allow(dead_code)]

use std::hash::{DefaultHasher, Hash, Hasher};

use bevy::prelude::*;
use sim::build::{ObjectIndex, ObjectKey};
use sim::peons::Brain;
use sim::protocol::clock::GameClock;
use sim::protocol::defs::GameData;
use sim::protocol::economy::Stock;
use sim::protocol::economy::{GoodKind, Ledger, LedgerPeriod, Money, RoomLedger, Wallet};
use sim::protocol::grime::Cleanliness;
use sim::protocol::guide::GuideState;
use sim::protocol::jobs::JobSummary;
use sim::protocol::jobs::StaffRole;
use sim::protocol::peons::StaffRoster;
use sim::protocol::peons::{Peon, PeonMotion, PeonStatus};
use sim::protocol::pests::{Nest, PestReport};
use sim::protocol::profile::PortProfile;
use sim::protocol::research::ResearchState;
use sim::protocol::rooms::{Room, RoomStatus};
use sim::protocol::ships::Ship;
use sim::protocol::ships::Traffic;
use sim::protocol::wear::OutOfOrder;
use sim::protocol::wear::WearReport;
use sim::ships::Visit;

// The standard ports and the commands that build them live in
// `server::ports`, shared with the `slots` tool that saves them as bases.
pub use server::ports::*;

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

// ---------------------------------------------------------------------------
// Comparing runs

/// Everything compared between runs at the end of a day.
#[derive(Debug, PartialEq)]
pub struct Snapshot {
    pub tick: u64,
    pub wallet: Money,
    pub ledger: Ledger,
    pub traffic: Traffic,
    pub rooms: Vec<(u32, RoomLedger)>,
    pub stocks: Vec<(Option<ObjectKey>, Stock)>,
    pub peons: Vec<(u64, String, String, Option<u64>, [u32; 3], PeonStatus)>,
    pub ships: Vec<(u64, Ship)>,
    pub reputation: u32,
    pub cleanliness: Option<Cleanliness>,
    pub jobs: Option<JobSummary>,
    pub research: Option<ResearchState>,
    pub guide: Option<GuideState>,
    /// Every nest, by tile.
    pub nests: Vec<Nest>,
    pub wear: Option<WearReport>,
    pub pests: Option<PestReport>,
    pub profile: Option<PortProfile>,
}

pub fn snapshot(app: &mut App) -> Snapshot {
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
    let mut nests: Vec<Nest> = world.query::<&Nest>().iter(world).cloned().collect();
    nests.sort_by(|a, b| (a.tile, &a.pest).cmp(&(b.tile, &b.pest)));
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
        research: world.get_resource::<ResearchState>().cloned(),
        guide: world.get_resource::<GuideState>().cloned(),
        nests,
        wear: world.get_resource::<WearReport>().cloned(),
        pests: world.get_resource::<PestReport>().cloned(),
        profile: world.get_resource::<PortProfile>().cloned(),
    }
}

/// A digest of every peon's position and doings, and the wallet.
pub fn digest(app: &mut App) -> u64 {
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
