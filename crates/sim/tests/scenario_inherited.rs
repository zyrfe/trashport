//! The inherited station: left alone for a game day it limps along, and a
//! scripted player who fixes each problem through real commands finishes
//! each guide step as the fix lands and does better every day after.
//!
//! ```text
//! cargo test -p sim --test scenario_inherited -- --nocapture
//! ```

mod scenario_support;

use bevy::prelude::*;
use scenario_support::*;
use sim::protocol::defs::GameData;
use sim::protocol::economy::{GoodKind, Money};
use sim::protocol::grime::Cleanliness;
use sim::protocol::guide::StepState;
use sim::protocol::jobs::StaffRole;
use sim::protocol::wear::OutOfOrder;

#[test]
fn explore_fixes() {
    let mut app = inherited();
    let mut log = DayLog::default();
    let start = wallet(&app);
    let report = |app: &App, what: &str, took: u64| {
        let ledger = app.world().resource::<sim::protocol::economy::Ledger>();
        eprintln!(
            "{what}: took {took} ticks, now {}, wallet {}, rewards {}, clean {}",
            now(app),
            wallet(app),
            ledger.all_time.rewards,
            app.world().resource::<Cleanliness>().rating
        );
    };
    run(&mut app, 20, &mut log);
    fix_fuel(&mut app);
    let t = until_done(&mut app, "fill_tank", 400, &mut log);
    report(&app, "fill_tank", t);
    fix_drinks(&mut app);
    let t = until_done(&mut app, "fair_drinks", 50, &mut log);
    report(&app, "fair_drinks", t);
    let t = until_done(&mut app, "first_ship", 3600, &mut log);
    report(&app, "first_ship", t);
    hire(&mut app, StaffRole::Janitor);
    let t = until_done(&mut app, "hire_janitor", 50, &mut log);
    report(&app, "hire_janitor", t);
    hire(&mut app, StaffRole::Technician);
    let t = until_done(&mut app, "fix_food", 1500, &mut log);
    report(&app, "fix_food", t);
    free_cabinet(&mut app);
    let t = until_done(&mut app, "free_cabinet", 50, &mut log);
    report(&app, "free_cabinet", t);
    let t = until_done(&mut app, "spruce_up", 3600, &mut log);
    report(&app, "spruce_up", t);
    build_bench(&mut app);
    let t = until_done(&mut app, "build_bench", 100, &mut log);
    report(&app, "build_bench", t);
    fund_research(&mut app);
    let t = until_done(&mut app, "fund_research", 50, &mut log);
    report(&app, "fund_research", t);
    let t = until_done(&mut app, "first_project", 3600, &mut log);
    report(&app, "first_project", t);
    for day in 1..=4 {
        run_to_end_of_day(&mut app, day, &mut log);
    }
    log.print("fixed");
    for s in &guide(&app).steps {
        eprintln!("  guide {} {:?} {:?}", s.id, s.state, s.progress);
    }
    let data = app.world().resource::<GameData>().clone();
    for d in &log.days {
        eprintln!(
            "  drinks sold {} refused {}, food sold {} refused {}",
            d.units_sold(&data, GoodKind::Drink),
            d.refused(&data, GoodKind::Drink),
            d.units_sold(&data, GoodKind::Food),
            d.refused(&data, GoodKind::Food),
        );
    }
    eprintln!("nests {} start {}", nests(&mut app), start);
    let _ = (Money::ZERO, StepState::Done);
    let world = app.world_mut();
    let _ = world.query_filtered::<(), With<OutOfOrder>>().iter(world).count();
}
