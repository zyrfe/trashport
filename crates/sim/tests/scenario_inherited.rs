//! The inherited station. Left alone for a game day it limps along: a ship
//! lands and gets little or no fuel, crews refuse the drinks, nobody reaches
//! the walled-up cabinet and the broken food cabinet sells nothing, for a
//! small profit and no pests. A scripted player who fixes each problem in
//! order through real commands finishes each guide step as its fix lands,
//! is paid each reward once, and does better every day after than the
//! do-nothing day. Over the network a joined client sees the scenario, the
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
use sim::protocol::scenario::ScenarioInfo;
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

/// Runs the inherited station untouched to the end of its first day.
fn do_nothing_day() -> DayRow {
    let mut app = inherited();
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

    // The walled-up cabinet cannot be walked to, by the same route check
    // customers use; the shed's cabinets can.
    assert!(!reachable(&app, WALLED_DRINKS), "the lean-to is sealed");
    assert!(reachable(&app, DRINKS) && reachable(&app, FOOD));
    {
        let nav = app.world().resource::<NavGrid>();
        let ramp = at(&app, RAMP.0, RAMP.1);
        let lean_to = at(&app, WALLED_DRINKS.0 + 1, WALLED_DRINKS.1);
        let shed = at(&app, DRINKS.0 + 1, DRINKS.1);
        assert!(nav.is_walkable(ramp) && nav.is_walkable(lean_to));
        assert!(nav.find_path(ramp, lean_to).is_none(), "no way in");
        assert!(nav.find_path(ramp, shed).is_some(), "the shed is open");
    }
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
    assert!(
        state.step("build_kit").is_none(),
        "the empty lot's step is not here"
    );

    // Two days alone.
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
    // Nobody reaches the walled-up cabinet; the food cabinet sells nothing.
    let walled = stock_at(&app, WALLED_DRINKS);
    assert!(walled.slots.iter().all(|s| s.units == 12), "{walled:?}");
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
    // The next ship goes away full.
    let took = until_done(&mut app, "first_ship", 3600, &mut log);
    eprintln!("  first_ship     done {took} ticks later");
    // 3, 4. Staff.
    assert_eq!(
        step_state(&app, "hire_janitor"),
        StepState::Active,
        "chapter two is open"
    );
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
    // 5. The walled-up cabinet.
    fix(&mut app, "free_cabinet", 30, &mut log, free_cabinet);
    assert!(reachable(&app, WALLED_DRINKS));
    // The janitor brings the rating up.
    until_done(&mut app, "spruce_up", 3600, &mut log);
    // 6. Research.
    fix(&mut app, "build_bench", 60, &mut log, build_bench);
    fix(&mut app, "fund_research", 30, &mut log, fund_research);
    until_done(&mut app, "first_project", 3600, &mut log);
    // Chapter four is open; the Truck Stop may well have come already.
    assert_ne!(
        step_state(&app, "truck_stop"),
        StepState::Locked,
        "chapter four is open"
    );

    for day in 1..=4 {
        run_to_end_of_day(&mut app, day, &mut log);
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
    assert!(
        stock_at(&app, WALLED_DRINKS)
            .slots
            .iter()
            .any(|s| s.units < 12),
        "the freed cabinet sells"
    );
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
    // nothing, and the next step opens.
    client
        .world_mut()
        .write_message(GuideCommand::SkipStep("fill_tank".into()));
    run_until(&mut server, &mut client, 2, "the skip", |_, c| {
        let guide = c.world().resource::<GuideState>();
        guide
            .step("fill_tank")
            .is_some_and(|s| s.state == StepState::Skipped)
            && guide
                .step("first_ship")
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
