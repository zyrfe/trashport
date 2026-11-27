//! End to end, headless: build a truck stop through real build commands,
//! hire a janitor, and let ships, crew, staff, mess and the economy run for
//! the first game day, up to the midnight payroll.

use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy_replicon::prelude::*;
use sim::SimPlugins;
use sim::build::ObjectIndex;
use sim::protocol::build::BuildCommand;
use sim::protocol::clock::{GameClock, GameSpeed, SpeedRequest, TICKS_PER_DAY};
use sim::protocol::coords::{Rotation, TilePos};
use sim::protocol::defs::GameData;
use sim::protocol::economy::{EconomyCommand, GoodKind, Ledger, Money, Stock, Wallet};
use sim::protocol::jobs::StaffRole;
use sim::protocol::peons::{Peon, PeonRole, StaffCommand, StaffRoster};
use sim::protocol::players::{Player, PlayerId};
use sim::protocol::ships::{Ship, Traffic};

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

/// A landing pad with a pump by its fuel socket, a tank, a drink and a food
/// cabinet, a bench and a bin by the crew ramp.
fn build_truck_stop(app: &mut App) {
    // The pad covers tiles 40..=51 on both axes. Its fuel socket is at about
    // (51.6, 43.6) and the crew ramp at about (42.5, 45.4), facing west.
    place(app, "landing_pad", 40, 40, 0);
    place(app, "fuel_pump", 52, 43, 0);
    place(app, "fuel_tank", 55, 36, 0);
    // West of the ramp, facing east towards it.
    place(app, "drink_cabinet", 35, 43, 1);
    place(app, "food_cabinet", 35, 46, 1);
    place(app, "bench", 36, 50, 0);
    place(app, "trash_bin", 37, 41, 0);
    app.update();
    assert_eq!(
        app.world().resource::<ObjectIndex>().len(),
        7,
        "everything was built"
    );
}

/// What the standard truck stop costs to build.
const BUILDING: i64 = 4000 + 600 + 1500 + 350 + 500 + 150 + 60;

fn hire_janitor(app: &mut App) {
    command(
        app,
        StaffCommand::Hire {
            role: StaffRole::Janitor,
        },
    );
    app.update();
    app.world_mut().run_schedule(FixedUpdate);
    assert_eq!(app.world().resource::<StaffRoster>().staff.len(), 1);
}

/// Sets every shelf, fuel included, to `factor` times the good's fair price.
fn price_everything(app: &mut App, factor: f64) {
    let data = app.world().resource::<GameData>().clone();
    let index = app.world().resource::<ObjectIndex>();
    let objects: Vec<(Entity, TilePos)> = index.iter().map(|(e, o)| (e, o.origin)).collect();
    let mut changes = Vec::new();
    for (entity, origin) in objects {
        let Some(stock) = app.world().get::<Stock>(entity) else {
            continue;
        };
        for (slot, shelf) in stock.slots.iter().enumerate() {
            let fair = data.good(&shelf.good).unwrap().fair_price;
            changes.push(EconomyCommand::SetPrice {
                object: origin,
                slot,
                price: fair.scaled(factor),
            });
        }
    }
    for change in changes {
        command(app, change);
    }
    app.update();
}

#[derive(Debug)]
struct Outcome {
    traffic: Traffic,
    ledger: Ledger,
    wallet_moved: Money,
    shelf_units: u32,
    litres: u32,
    crew_still_out: usize,
    /// Revenue and gross profit of fuel, and of everything else.
    fuel: (Money, Money),
    shelves: (Money, Money),
    /// The wallet at the start and the lowest it went.
    start: Money,
    lowest: Money,
}

fn run(price_factor: Option<f64>, ticks: u64) -> Outcome {
    let mut app = server();
    let start = app.world().resource::<Wallet>().balance;
    build_truck_stop(&mut app);
    hire_janitor(&mut app);
    if let Some(factor) = price_factor {
        price_everything(&mut app, factor);
    }
    let mut lowest = app.world().resource::<Wallet>().balance;
    let mut max_peons = 0;
    for _ in 0..ticks {
        app.world_mut().run_schedule(FixedUpdate);
        let mut peons = app.world_mut().query::<&Peon>();
        max_peons = max_peons.max(peons.iter(app.world()).count());
        lowest = lowest.min(app.world().resource::<Wallet>().balance);
    }
    assert!(max_peons > 0, "crew came ashore");
    let world = app.world_mut();
    let data = world.resource::<GameData>().clone();
    let ledger = world.resource::<Ledger>().clone();
    let traffic = world.resource::<Traffic>().clone();
    let wallet_moved = world.resource::<Wallet>().balance - start;
    let units_of = |kinds: &[GoodKind]| {
        ledger
            .all_time
            .goods
            .iter()
            .filter(|g| kinds.contains(&data.good(&g.good).unwrap().kind))
            .map(|g| g.units_sold)
            .sum::<u32>()
    };
    let money_of = |fuel: bool| {
        let goods = ledger
            .all_time
            .goods
            .iter()
            .filter(|g| (data.good(&g.good).unwrap().kind == GoodKind::Fuel) == fuel);
        goods.fold((Money::ZERO, Money::ZERO), |(revenue, profit), g| {
            (revenue + g.revenue, profit + g.gross_profit())
        })
    };
    // Crew still ashore must belong to a ship still docked.
    let mut ships = world.query::<(Entity, &Ship)>();
    let docked: Vec<Entity> = ships.iter(world).map(|(e, _)| e).collect();
    let mut peons = world.query::<&Peon>();
    let crew_still_out = peons
        .iter(world)
        .filter(|peon| {
            let PeonRole::Crew { ship } = peon.role else {
                // Staff.
                return false;
            };
            assert!(docked.contains(&ship), "crew of a ship that left");
            true
        })
        .count();
    Outcome {
        shelf_units: units_of(&[GoodKind::Drink, GoodKind::Food]),
        litres: units_of(&[GoodKind::Fuel]),
        fuel: money_of(true),
        shelves: money_of(false),
        traffic,
        ledger,
        wallet_moved,
        crew_still_out,
        start,
        lowest,
    }
}

/// The cabinets' share of gross profit.
fn shelf_share(outcome: &Outcome) -> f64 {
    let total = outcome.fuel.1 + outcome.shelves.1;
    outcome.shelves.1.0 as f64 / total.0.max(1) as f64
}

fn report(label: &str, outcome: &Outcome) {
    let all = &outcome.ledger.all_time;
    eprintln!(
        "{label}: {} ships landed ({} after circling), {} departed ({} refuelled, {} fuel too \
         dear, {} short), {} turned away, {} recalled; {} litres and {} drinks and snacks sold; revenue {}, cost of goods {}, \
         fees {}, operating profit {}; restock {}, building {}; wallet moved {}\n  \
         fuel revenue {} (gross profit {}), cabinets revenue {} (gross profit {}, {:.0}% of gross \
         profit); wages {}, hiring {}; wallet started at {}, lowest {}",
        outcome.traffic.landed,
        outcome.traffic.held,
        outcome.traffic.departed,
        outcome.traffic.refuelled,
        outcome.traffic.fuel_too_expensive,
        outcome.traffic.short_of_fuel,
        outcome.traffic.turned_away,
        outcome.traffic.recalled,
        outcome.litres,
        outcome.shelf_units,
        all.revenue(),
        all.cost_of_goods(),
        all.landing_fees,
        all.operating_profit(),
        all.restock,
        all.building,
        outcome.wallet_moved,
        outcome.fuel.0,
        outcome.fuel.1,
        outcome.shelves.0,
        outcome.shelves.1,
        shelf_share(outcome) * 100.0,
        all.wages,
        all.hiring,
        outcome.start,
        outcome.lowest,
    );
    for good in &all.goods {
        eprintln!(
            "  {:<14} {:>5} sold {:>4} refused  revenue {:>12}  cost {:>12}  margin {:>5.1}%",
            good.good,
            good.units_sold,
            good.refused,
            good.revenue.to_string(),
            good.cost.to_string(),
            good.margin().unwrap_or(0.0) * 100.0
        );
    }
}

/// The first game day, 6:00 to midnight, and the midnight payroll.
const TICKS: u64 = TICKS_PER_DAY * 3 / 4 + 1;

#[test]
fn a_truck_stop_trades_at_a_profit() {
    let outcome = run(None, TICKS);
    report("default prices", &outcome);
    let traffic = &outcome.traffic;
    let all = &outcome.ledger.all_time;

    // Landing and lifting off take 8 seconds each, and crews shop longer,
    // so one pad sees three or four ships on the first day. A ship that
    // finds the pad busy circles for it, so most of what comes is served.
    assert!(traffic.landed >= 3, "ships landed");
    assert!(
        traffic.turned_away * 3 <= traffic.landed,
        "{} landed, {} turned away",
        traffic.landed,
        traffic.turned_away
    );
    assert!(traffic.departed + 1 >= traffic.landed, "and left");
    assert!(traffic.refuelled >= 2, "ships were served");
    assert!(outcome.litres > 0 && traffic.litres_sold == outcome.litres as u64);
    assert!(outcome.shelf_units >= 12, "the cabinets sold things");
    assert_eq!(
        traffic.crew_left_behind, 0,
        "every crew member got back aboard"
    );
    assert!(outcome.crew_still_out <= 6);
    // Every credit is in the books.
    assert_eq!(outcome.wallet_moved, all.net_cash());
    assert_eq!(all.building, Money::credits(BUILDING));
    // Trading made money at the default prices, every good at a margin.
    for good in &all.goods {
        assert!(
            good.units_sold == 0 || good.gross_profit() > Money::ZERO,
            "{} sells at a margin",
            good.good
        );
    }
    // The cabinets are a real part of the business: about a third of gross
    // profit, the rest from fuel.
    let share = shelf_share(&outcome);
    assert!((0.2..=0.45).contains(&share), "cabinets {:.0}%", share * 100.0);
    // One janitor, hired at 6:00, is paid 18 hours of a day's wage at
    // midnight, and the first day still turns a profit after that and the
    // hiring fee.
    let janitor = outcome_staff_terms();
    assert_eq!(all.hiring, janitor.0);
    assert_eq!(all.wages, Money(janitor.1.0 * 3 / 4));
    assert!(
        all.operating_profit() - all.hiring > Money::ZERO,
        "operating profit {} less hiring {}",
        all.operating_profit(),
        all.hiring
    );
    // Building, stocking and hiring leave money in hand.
    assert!(outcome.lowest > Money::credits(3000), "lowest {}", outcome.lowest);
}

/// The janitor's hiring fee and daily wage from `staff.ron`.
fn outcome_staff_terms() -> (Money, Money) {
    let app = server();
    let def = app
        .world()
        .resource::<GameData>()
        .staff(StaffRole::Janitor)
        .unwrap()
        .clone();
    (def.hire_fee, def.wage)
}

#[test]
fn prices_far_above_fair_sell_clearly_less() {
    let fair = run(None, TICKS);
    let gouging = run(Some(1.8), TICKS);
    report("default prices", &fair);
    report("1.8 x fair", &gouging);
    assert!(
        gouging.shelf_units * 3 < fair.shelf_units,
        "cabinets sell far less: {} vs {}",
        gouging.shelf_units,
        fair.shelf_units
    );
    assert!(
        gouging.litres * 3 < fair.litres,
        "pumps sell far less: {} vs {}",
        gouging.litres,
        fair.litres
    );
    let refused = |o: &Outcome| {
        o.ledger
            .all_time
            .goods
            .iter()
            .map(|g| g.refused)
            .sum::<u32>()
    };
    assert!(refused(&gouging) > refused(&fair));
    assert!(
        gouging.ledger.all_time.operating_profit() < fair.ledger.all_time.operating_profit(),
        "and the higher margin does not make up for it"
    );
    assert_eq!(gouging.traffic.crew_left_behind, 0);
    assert_eq!(gouging.wallet_moved, gouging.ledger.all_time.net_cash());
}

/// Runs the server on frames of `frame` real time at `speed`, as a game
/// does, until the clock reaches `ticks`. Returns the tick reached and the
/// state then.
fn run_at_speed(
    speed: GameSpeed,
    frame: Duration,
    ticks: impl Fn(u64) -> bool,
) -> (u64, Traffic, Ledger, Money) {
    let mut app = server();
    build_truck_stop(&mut app);
    app.insert_resource(TimeUpdateStrategy::ManualDuration(frame));
    let player = app
        .world_mut()
        .spawn(Player {
            id: PlayerId(1),
            color: PlayerId(1).color(),
            net_id: 0,
        })
        .id();
    app.update();
    app.world_mut().get_mut::<SpeedRequest>(player).unwrap().0 = speed;
    let mut frames = 0;
    while !ticks(app.world().resource::<GameClock>().tick) {
        app.update();
        frames += 1;
        assert!(frames < 100_000);
    }
    assert_eq!(app.world().resource::<GameClock>().speed, speed);
    let world = app.world();
    (
        world.resource::<GameClock>().tick,
        world.resource::<Traffic>().clone(),
        world.resource::<Ledger>().clone(),
        world.resource::<Wallet>().balance,
    )
}

/// Everything runs on ticks, so 3x reaches the same state as 1x tick for
/// tick, in a third of the frames.
#[test]
fn game_speed_changes_pace_not_outcome() {
    let target = 1200;
    let fast = run_at_speed(GameSpeed::Fastest, Duration::from_millis(80), |t| {
        t >= target
    });
    let normal = run_at_speed(GameSpeed::Normal, Duration::from_millis(100), |t| {
        t >= fast.0
    });
    assert_eq!(normal.0, fast.0);
    assert!(fast.1.landed > 0 && fast.2.all_time.units_sold() > 0);
    assert_eq!(normal.1, fast.1);
    assert_eq!(normal.2, fast.2);
    assert_eq!(normal.3, fast.3);
}

/// A one-pad gas station over three whole days: ships that find the pad
/// busy circle and land when it frees, so it serves most of what arrives,
/// and the ship-service term of reputation stays positive. On the first
/// day, a gas station's, hardly any are turned away; once it is a Truck
/// Stop, star buses hold the pad for their layover and a few more are, the
/// sign that a second pad is due.
#[test]
fn one_pad_serves_most_of_what_arrives() {
    let mut app = server();
    place(&mut app, "landing_pad", 40, 40, 0);
    place(&mut app, "fuel_pump", 52, 43, 0);
    place(&mut app, "fuel_tank", 55, 36, 0);
    place(&mut app, "drink_cabinet", 35, 43, 1);
    app.update();
    let mut seen = Traffic::default();
    let mut days = Vec::new();
    for day in 1..=3 {
        let end = TICKS_PER_DAY * day - TICKS_PER_DAY / 4;
        while app.world().resource::<GameClock>().tick < end {
            app.world_mut().run_schedule(FixedUpdate);
        }
        let traffic = app.world().resource::<Traffic>().clone();
        let class = app
            .world()
            .resource::<sim::protocol::profile::PortProfile>()
            .class
            .0;
        let landed = traffic.landed - seen.landed;
        let away = traffic.turned_away - seen.turned_away;
        eprintln!(
            "day {day} (class {class}): {landed} landed ({} after circling), {away} turned away, \
             {} refuelled",
            traffic.held - seen.held,
            traffic.refuelled - seen.refuelled,
        );
        days.push((landed, away));
        seen = traffic;
    }
    let (landed, away) = days
        .iter()
        .fold((0, 0), |(l, a), (dl, da)| (l + dl, a + da));
    assert!(days[0].1 <= 1, "the first day: {:?}", days[0]);
    assert!(seen.held > 0, "ships circled and landed");
    assert!(landed >= 12, "{landed} ships in three days");
    assert!(
        away * 7 <= landed * 3,
        "most are served: {landed} landed, {away} turned away"
    );
    let profile = app.world().resource::<sim::protocol::profile::PortProfile>();
    let service = profile
        .term(sim::protocol::profile::ReputationSignal::ShipService)
        .unwrap();
    assert!(service.points > 0.0, "ship service {}", service.detail);
}
