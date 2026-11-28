//! The whole guide, start to finish, on the inherited station: a scripted
//! player who does what each step asks, a game hour after it is asked (time
//! to read the hint and find the button) and once it can afford it with a
//! little to spare. Reports how many game days the guide takes; it should
//! be three to five of sensible play.
//!
//! Slow in a debug build, so ignored there; run it with
//!
//! ```text
//! cargo test -p sim --test guide_full_run -- --include-ignored --nocapture
//! ```

mod scenario_support;

use bevy::prelude::*;
use scenario_support::*;
use sim::protocol::clock::{GameClock, TICKS_PER_DAY};
use sim::protocol::defs::GameData;
use sim::protocol::economy::{Ledger, Money};
use sim::protocol::guide::StepState;
use sim::protocol::jobs::StaffRole;
use sim::protocol::profile::PortProfile;
use sim::protocol::rooms::{Room, RoomStatus};

/// How long the scripted player takes to read a step and act on it: a game
/// hour, 15 seconds at 1x.
const READ_TICKS: u64 = 150;

/// What the scripted player does when a step is active, and what it costs,
/// if it costs something it has to save up for.
fn act(app: &mut App, step: &str) -> bool {
    match step {
        "fill_tank" => fix_fuel(app),
        "fair_drinks" => fix_drinks(app),
        "hire_janitor" => hire(app, StaffRole::Janitor),
        "fix_food" => hire(app, StaffRole::Technician),
        "clear_rubble" => clear_rubble(app),
        "patch_wall" => patch_wall(app),
        "flip_sign" => set_open(app, true),
        "build_bench" => {
            if wallet(app) < Money::credits(1500) {
                return false;
            }
            build_bench(app)
        }
        "fund_research" => fund_research(app),
        "snack_bar" => {
            if wallet(app) < Money::credits(1000) {
                return false;
            }
            build_snack_bar(app)
        }
        "second_pad" => {
            if wallet(app) < Money::credits(6500) {
                return false;
            }
            build_second_pad(app)
        }
        // Waiting is all these ask.
        _ => {}
    }
    true
}

#[cfg_attr(debug_assertions, ignore = "slow in a debug build")]
#[test]
fn the_whole_guide_in_a_few_days() {
    let mut app = inherited();
    let mut log = DayLog::default();
    let start = wallet(&app);
    let data = app.world().resource::<GameData>().clone();
    let mut acted: Vec<String> = Vec::new();
    let mut done_at: Vec<(String, u64)> = Vec::new();
    let limit = TICKS_PER_DAY * 8;
    let mut lowest = start;
    let mut seen_at: Vec<(String, u64)> = Vec::new();
    while !guide(&app).finished {
        assert!(
            now(&app) < limit,
            "the guide is not done after eight days: {:?}",
            guide(&app)
        );
        // Act on each active step once, a game hour after it shows, when it
        // can be afforded.
        let active: Vec<String> = guide(&app).active().map(|s| s.id.clone()).collect();
        for id in active {
            if !seen_at.iter().any(|(seen, _)| seen == &id) {
                seen_at.push((id.clone(), now(&app)));
            }
            let shown = seen_at
                .iter()
                .find(|(seen, _)| seen == &id)
                .map_or(0, |(_, t)| *t);
            if now(&app) < shown + READ_TICKS {
                continue;
            }
            if !acted.contains(&id) && act(&mut app, &id) {
                acted.push(id);
            }
        }
        step(&mut app);
        log.watch(&mut app);
        lowest = lowest.min(wallet(&app));
        for s in &guide(&app).steps {
            if s.state == StepState::Done && !done_at.iter().any(|(id, _)| id == &s.id) {
                done_at.push((s.id.clone(), now(&app)));
            }
        }
    }
    let clock = app.world().resource::<GameClock>().clone();
    let days = clock.tick as f64 / TICKS_PER_DAY as f64;
    eprintln!(
        "the guide took {days:.2} game days, to day {} {:02}:{:02}",
        clock.day(),
        clock.hour(),
        clock.minute()
    );
    for (id, tick) in &done_at {
        eprintln!(
            "  {:<14} done at tick {:>5} (day {:.2})",
            id,
            tick,
            *tick as f64 / TICKS_PER_DAY as f64
        );
    }
    run_to_end_of_day(&mut app, log.days.len() as u64 + 1, &mut log);
    log.print("following the guide");
    let ledger = app.world().resource::<Ledger>().clone();
    let profile = app.world().resource::<PortProfile>().clone();
    eprintln!(
        "  rewards {}, class {}, reputation {:.0}, wallet {} -> {} (lowest {})",
        ledger.all_time.rewards,
        data.profile.class_name(profile.class),
        profile.reputation,
        start,
        wallet(&app),
        lowest
    );
    let world = app.world_mut();
    let rooms: Vec<(Room, RoomStatus)> = world
        .query::<(&Room, &RoomStatus)>()
        .iter(world)
        .map(|(r, s)| (r.clone(), s.clone()))
        .collect();
    for (room, status) in &rooms {
        eprintln!(
            "  room {} ({}): working {}",
            room.name, room.kind, status.working
        );
    }

    // Every step done, none skipped, every reward paid once.
    let state = guide(&app).clone();
    assert!(state.steps.iter().all(|s| s.state == StepState::Done));
    let rewards: Money = state.steps.iter().map(|s| s.reward).sum();
    assert_eq!(ledger.all_time.rewards, rewards, "each reward booked once");
    assert!(profile.class.0 >= 1, "a Truck Stop");
    assert!(
        rooms
            .iter()
            .any(|(r, s)| r.kind == "snack_bar" && s.working)
    );
    assert!(
        (2.0..=5.5).contains(&days),
        "the guide should take three to five game days, took {days:.2}"
    );
    assert!(lowest > Money::ZERO, "never broke");
    assert_eq!(
        wallet(&app) - start,
        ledger.all_time.net_cash(),
        "every credit is in the books"
    );
}
