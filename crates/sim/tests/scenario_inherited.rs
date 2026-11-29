//! The inherited station. It starts closed: no ship comes until the sign
//! is turned. Opened and otherwise left alone for a game day it limps
//! along: a ship lands and gets little or no fuel, crews refuse the drinks,
//! the toilet block with its storm-blown wall does not work and the broken
//! food cabinet sells nothing, for a small profit and no pests. A scripted
//! player who fixes each problem in order through real commands, and only
//! then opens, finishes each guide step as its fix lands, is paid each
//! reward once, and does better every day after than the do-nothing day. Over the network a joined client sees the scenario, the
//! guide and the steps being done, and can skip one.
//!
//! ```text
//! cargo test -p sim --test scenario_inherited -- --nocapture
//! ```

mod scenario_support;

use std::net::{Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use bevy::ecs::message::Messages;
use bevy::prelude::*;
use scenario_support::*;
use sim::SimPlugins;
use sim::build::ObjectIndex;
use sim::content::ModelMetas;
use sim::nav::NavGrid;
use sim::net::{ListenAddr, LocalPlayer, NetMode, NetPlugin};
use sim::protocol::defs::GameData;
use sim::protocol::economy::{EconomyCommand, GoodKind, Ledger, Money};
use sim::protocol::guide::{
    GuideCommand, GuidePointer, GuideState, GuideStepCompleted, InspectorControl, StepState,
};
use sim::protocol::jobs::StaffRole;
use sim::protocol::rooms::{RoomProblem, Side};
use sim::protocol::scenario::ScenarioInfo;
use sim::protocol::ships::Traffic;
use sim::protocol::site::Site;
use sim::protocol::wear::OutOfOrder;
use sim::scenario::StartingScenario;

const START: Money = Money::credits(3500);

fn reachable(app: &App, spot: (i32, i32)) -> bool {
    let world = app.world();
    let entity = entity_at(app, spot);
    let object = world.resource::<ObjectIndex>().get(entity).unwrap();
    sim::guide::reachable(
        world.resource::<NavGrid>(),
        world.get_resource::<ModelMetas>(),
        object,
    )
}

/// Runs the inherited station, opened at once and otherwise untouched, to
/// the end of its first day.
fn do_nothing_day() -> DayRow {
    let mut app = inherited();
    set_open(&mut app, true);
    let mut log = DayLog::default();
    run_to_end_of_day(&mut app, 1, &mut log);
    log.days[0].clone()
}

#[test]
fn left_alone_it_limps_along() {
    let mut app = inherited();
    let data = app.world().resource::<GameData>().clone();
    assert_eq!(wallet(&app), START);
    assert_eq!(
        app.world().resource::<ScenarioInfo>().id,
        "inherited_station"
    );

    // The shed's cabinets can be walked to, by the same route check
    // customers use.
    assert!(reachable(&app, DRINKS) && reachable(&app, FOOD));
    // The toilet block is a room from the start, with its stalls reached
    // through the hatch, but it does not work: its east side is a hole
    // wider than any doorway, with the fallen wall lying across it.
    assert!(reachable(&app, STALL), "in through the hatch");
    {
        let nav = app.world().resource::<NavGrid>();
        let ramp = at(&app, RAMP.0, RAMP.1);
        let outside = at(&app, HATCH.0, HATCH.1);
        let inside = at(&app, HATCH.0, HATCH.1 - 1);
        assert!(nav.find_path(ramp, outside).is_some());
        let path = nav.find_path(outside, inside).expect("the hatch opens");
        assert!(path.len() <= 3, "straight through the hatch: {path:?}");
    }
    for spot in RUBBLE {
        let rubble = entity_at(&app, spot);
        let def = &app.world().resource::<ObjectIndex>().get(rubble).unwrap().def;
        assert_eq!(def, "rubble");
    }
    let (name, status) = toilet_block(&mut app);
    assert_eq!(name, "Vexa's Throne Room");
    assert!(!status.working);
    assert!(
        status
            .problems
            .iter()
            .any(|p| matches!(
                p,
                RoomProblem::NeedsWall { side: Side::East, .. }
                    | RoomProblem::EntranceTooWide { side: Side::East, .. }
            )),
        "the east side is open: {status:?}"
    );
    // Closed: nothing lands for a game hour and more.
    assert!(!is_open(&app), "the sign says closed");
    run(&mut app, 1200, &mut DayLog::default());
    assert_eq!(app.world().resource::<Traffic>().landed, 0, "nobody lands");
    // The guide opens on the first two problems, pointing at them.
    step(&mut app);
    let tank = at(&app, TANK.0, TANK.1);
    let cabinet = at(&app, DRINKS.0, DRINKS.1);
    let state = guide(&app).clone();
    assert_eq!(state.current_chapter().unwrap().title, "Keep the lights on");
    let fill = state.step("fill_tank").unwrap();
    assert_eq!(fill.state, StepState::Active);
    assert_eq!(
        fill.pointer,
        GuidePointer::Inspector {
            control: InspectorControl::AutoRestock,
            object: Some(tank)
        }
    );
    let drinks = state.step("fair_drinks").unwrap();
    assert_eq!(drinks.state, StepState::Active);
    assert_eq!(
        drinks.pointer,
        GuidePointer::Inspector {
            control: InspectorControl::Price,
            object: Some(cabinet)
        }
    );
    assert_eq!(state.step("first_ship").unwrap().state, StepState::Locked);
    assert_eq!(state.step("flip_sign").unwrap().state, StepState::Locked);
    assert!(
        state.step("build_kit").is_none(),
        "the empty lot's step is not here"
    );

    // Opened, then two days alone.
    set_open(&mut app, true);
    let mut log = DayLog::default();
    let mut nests_by = Vec::new();
    while log.days.len() < 2 {
        step(&mut app);
        log.watch(&mut app);
        if now(&app).is_multiple_of(600) {
            nests_by.push((now(&app), nests(&mut app)));
        }
    }
    log.print("left alone");
    let day = &log.days[0];
    eprintln!(
        "the do-nothing day: operating profit {}, {} ships, {} served, {} litres sold, {} crews \
         thought the drinks too expensive",
        day.profit(),
        day.landed,
        day.refuelled,
        day.litres,
        log.too_expensive
    );
    // A ship lands, and gets little or no fuel.
    assert!(day.landed >= 3, "ships come");
    assert_eq!(day.refuelled, 0, "nobody leaves with all they wanted");
    assert!(day.short_of_fuel + day.no_fuel >= 1);
    assert!(day.litres <= 60, "only what was in the tank");
    // Crews refuse the drinks.
    assert!(
        log.too_expensive >= 3,
        "crews think the drinks too expensive"
    );
    assert!(day.refused(&data, GoodKind::Drink) >= 3);
    assert_eq!(day.units_sold(&data, GoodKind::Drink), 0);
    // The toilet block still does not work; the food cabinet sells nothing.
    assert!(!toilet_block(&mut app).1.working);
    assert_eq!(day.units_sold(&data, GoodKind::Food), 0);
    let food = entity_at(&app, FOOD);
    assert!(
        app.world().get::<OutOfOrder>(food).is_some(),
        "still broken"
    );
    assert!(stock_at(&app, FOOD).slots.iter().all(|s| s.units == 3));
    // A small profit, not a collapse, and no pests in two days.
    assert!(
        (Money::credits(-300)..=Money::credits(500)).contains(&day.profit()),
        "a small profit or loss: {}",
        day.profit()
    );
    assert!(wallet(&app) > START - Money::credits(300));
    assert!(
        nests_by.iter().all(|(_, n)| *n == 0),
        "no nests in the first two days: {nests_by:?}"
    );
    // The mess shows, and gets worse.
    assert!(log.days[0].cleanliness < 90 && log.days[1].cleanliness < log.days[0].cleanliness);
}

/// The rewards of every step done so far.
fn rewards_due(app: &App) -> Money {
    guide(app)
        .steps
        .iter()
        .filter(|s| s.state == StepState::Done)
        .map(|s| s.reward)
        .sum()
}

/// Applies `fix` to a step that is open and not done, and waits until it is.
fn fix(app: &mut App, id: &str, limit: u64, log: &mut DayLog, fix: impl FnOnce(&mut App)) -> u64 {
    assert_eq!(
        step_state(app, id),
        StepState::Active,
        "`{id}` is open before its fix"
    );
    fix(app);
    let took = until_done(app, id, limit, log);
    let booked = app.world().resource::<Ledger>().all_time.rewards;
    assert_eq!(
        booked,
        rewards_due(app),
        "after `{id}`, each reward booked once"
    );
    eprintln!(
        "  {id:<14} done {took:>4} ticks after its fix, at tick {}; rewards so far {}",
        now(app),
        booked
    );
    took
}

#[test]
fn a_player_fixes_it_step_by_step() {
    let nothing = do_nothing_day();
    let mut app = inherited();
    let mut log = DayLog::default();
    run(&mut app, 20, &mut log);
    eprintln!("fixing the inheritance:");
    // 1. Fuel: restock and auto-restock. Done when the delivery arrives.
    fix(&mut app, "fill_tank", 300, &mut log, fix_fuel);
    // 2. Prices: done within a guide update.
    let took = fix(&mut app, "fair_drinks", 30, &mut log, fix_drinks);
    assert!(took <= 20);
    // Chapter two: staff, the toilet block, and the mess, all while closed.
    assert_eq!(
        step_state(&app, "hire_janitor"),
        StepState::Active,
        "chapter two is open"
    );
    assert!(!is_open(&app));
    fix(&mut app, "hire_janitor", 30, &mut log, |app| {
        hire(app, StaffRole::Janitor)
    });
    fix(&mut app, "fix_food", 1500, &mut log, |app| {
        hire(app, StaffRole::Technician)
    });
    assert!(
        app.world()
            .get::<OutOfOrder>(entity_at(&app, FOOD))
            .is_none()
    );
    // 5. The toilet block. Walling the hole first fails where the rubble
    // lies across it.
    let east = |app: &App, z: i32| {
        let a = at(app, 2, z);
        a.west_edge()
    };
    patch_wall(&mut app);
    step(&mut app);
    {
        let grid = app.world().resource::<sim::grid::Grid>();
        assert!(
            !grid.has_wall(east(&app, -11)) && !grid.has_wall(east(&app, -10)),
            "no wall through the rubble"
        );
    }
    assert!(!toilet_block(&mut app).1.working);
    fix(&mut app, "clear_rubble", 30, &mut log, clear_rubble);
    fix(&mut app, "patch_wall", 30, &mut log, patch_wall);
    let (_, status) = toilet_block(&mut app);
    assert!(status.working, "{status:?}");
    // The janitor brings the rating up, with no customers to undo it.
    until_done(&mut app, "spruce_up", 3600, &mut log);
    assert_eq!(app.world().resource::<Traffic>().landed, 0, "still closed");
    // Chapter three: open up, and the next ship goes away full.
    fix(&mut app, "flip_sign", 30, &mut log, |app| set_open(app, true));
    let took = until_done(&mut app, "first_ship", 3600, &mut log);
    eprintln!("  first_ship     done {took} ticks later");
    // 6. Research.
    fix(&mut app, "build_bench", 60, &mut log, build_bench);
    fix(&mut app, "fund_research", 30, &mut log, fund_research);
    until_done(&mut app, "first_project", 3600, &mut log);
    // The next chapter is open; the Truck Stop may well have come already.
    assert_ne!(
        step_state(&app, "truck_stop"),
        StepState::Locked,
        "the move-up chapter is open"
    );

    // Crews use the toilets, through the hatch.
    let mut most_in_toilets = 0;
    for day in 1..=4 {
        while log.days.len() < day as usize {
            step(&mut app);
            log.watch(&mut app);
            most_in_toilets = most_in_toilets.max(customers_in_toilets(&mut app));
        }
    }
    log.print("fixed");
    eprintln!(
        "do-nothing day: operating profit {}; fixed days: {:?}",
        nothing.profit(),
        log.days
            .iter()
            .map(|d| d.profit().whole())
            .collect::<Vec<_>>()
    );
    for d in &log.days {
        assert!(
            d.profit() > nothing.profit(),
            "day {} ({}) beats the do-nothing day ({})",
            d.day,
            d.profit(),
            nothing.profit()
        );
        assert!(d.refuelled > 0, "day {}: ships served", d.day);
    }
    // The second day on is better by a margin.
    for d in &log.days[1..] {
        assert!(d.profit() > nothing.profit() + Money::credits(400));
    }
    let data = app.world().resource::<GameData>().clone();
    let sold = |kind| {
        log.days[1..]
            .iter()
            .map(|d| d.units_sold(&data, kind))
            .sum::<u32>()
    };
    assert!(sold(GoodKind::Drink) > 0 && sold(GoodKind::Food) > 0);
    assert!(most_in_toilets > 0, "customers go in to the toilets");
    let ledger = app.world().resource::<Ledger>().clone();
    assert_eq!(
        wallet(&app) - START,
        ledger.all_time.net_cash(),
        "every credit is in the books"
    );
}

// ---------------------------------------------------------------------------
// Over the network

fn net_app(mode: NetMode, choice: Option<StartingScenario>) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, SimPlugins.set(NetPlugin { mode })));
    if let Some(choice) = choice {
        app.insert_resource(choice);
    }
    app.finish();
    app.cleanup();
    app
}

fn run_until(
    server: &mut App,
    client: &mut App,
    ticks: u32,
    what: &str,
    mut done: impl FnMut(&mut App, &mut App) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        for _ in 0..ticks {
            server.world_mut().run_schedule(FixedUpdate);
        }
        server.update();
        client.update();
        if done(server, client) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn drain<M: Message + Clone>(app: &mut App) -> Vec<M> {
    app.world_mut()
        .resource_mut::<Messages<M>>()
        .drain()
        .collect()
}

#[test]
fn a_joined_client_sees_the_inheritance() {
    let mut server = net_app(
        NetMode::Host { port: 0 },
        Some(StartingScenario::inherited_station()),
    );
    server.update();
    let built = server.world().resource::<ObjectIndex>().len();
    let port = server.world().resource::<ListenAddr>().0.port();
    let mut client = net_app(
        NetMode::Join {
            addr: SocketAddr::new(Ipv4Addr::LOCALHOST.into(), port),
        },
        None,
    );
    run_until(&mut server, &mut client, 0, "the client to join", |_, c| {
        let w = c.world();
        w.resource::<LocalPlayer>().entity.is_some()
            && w.get_resource::<Site>().is_some()
            && w.get_resource::<ScenarioInfo>().is_some()
            && w.get_resource::<GuideState>().is_some_and(|g| {
                g.step("fill_tank")
                    .is_some_and(|s| s.state == StepState::Active)
            })
            && w.resource::<ObjectIndex>().len() == built
    });
    {
        let w = client.world();
        let info = w.resource::<ScenarioInfo>();
        assert_eq!(info.id, "inherited_station");
        assert_eq!(info.name, "The Inheritance");
        assert!(info.intro.contains("Vexa") && info.applied);
        let guide = w.resource::<GuideState>();
        assert_eq!(guide.chapters[0].title, "Keep the lights on");
        assert!(!guide.dismissed && !guide.finished);
    }
    assert_eq!(
        server.world().resource::<ObjectIndex>().len(),
        built,
        "a joining client does not set the scenario up again"
    );

    // The client fixes the drinks; every client hears the step being done.
    let data = client.world().resource::<GameData>().clone();
    let site = client.world().resource::<Site>().clone();
    let anchor = sim::protocol::coords::TilePos::new(
        site.start_focus.0.floor() as i32,
        site.start_focus.1.floor() as i32,
        0,
    );
    let cabinet = anchor.offset(DRINKS.0, DRINKS.1);
    for (slot, good) in ["sludge_fizz", "nebula_nectar", "brine_shake"]
        .iter()
        .enumerate()
    {
        client.world_mut().write_message(EconomyCommand::SetPrice {
            object: cabinet,
            slot,
            price: data.good(good).unwrap().fair_price,
        });
    }
    let mut heard = Vec::new();
    run_until(
        &mut server,
        &mut client,
        2,
        "the step to be done",
        |_, c| {
            heard.extend(drain::<GuideStepCompleted>(c));
            c.world()
                .resource::<GuideState>()
                .step("fair_drinks")
                .is_some_and(|s| s.state == StepState::Done)
                && !heard.is_empty()
        },
    );
    assert_eq!(heard[0].step, "fair_drinks");
    assert_eq!(heard[0].title, "Drinks fit for commoners");
    assert_eq!(heard[0].reward, Money::credits(75));
    assert_eq!(
        server.world().resource::<Ledger>().all_time.rewards,
        Money::credits(75)
    );

    // The client skips the fuel step: it is skipped for everyone, pays
    // nothing, and the next chapter opens.
    client
        .world_mut()
        .write_message(GuideCommand::SkipStep("fill_tank".into()));
    run_until(&mut server, &mut client, 2, "the skip", |_, c| {
        let guide = c.world().resource::<GuideState>();
        guide
            .step("fill_tank")
            .is_some_and(|s| s.state == StepState::Skipped)
            && guide
                .step("hire_janitor")
                .is_some_and(|s| s.state == StepState::Active)
    });
    let step = client
        .world()
        .resource::<GuideState>()
        .step("fill_tank")
        .cloned()
        .unwrap();
    assert_eq!(step.reward, Money::ZERO);
    // A step that does not exist is refused.
    client
        .world_mut()
        .write_message(GuideCommand::SkipStep("teleport".into()));
    let mut reasons = Vec::new();
    run_until(&mut server, &mut client, 0, "the refusal", |_, c| {
        reasons.extend(
            drain::<sim::protocol::feedback::CommandRejected>(c)
                .into_iter()
                .map(|r| r.reason),
        );
        !reasons.is_empty()
    });
    assert_eq!(reasons, ["No guide step `teleport`"]);
}
