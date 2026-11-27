//! The first game days of a new game, on the real data and real commands:
//! nothing should force a loss before the player has the tools to respond.
//!
//! - **Played sensibly.** The gas-station kit (a pad, a pump, a tank and a
//!   drink cabinet), then a bench once the first ship has come, then a
//!   janitor once the wallet can spare the fee and a few days' wages. Over
//!   two days the stop trades at a profit every day, the wallet never runs
//!   low, nobody leaves without fuel, it stays clean, no pests come, and it
//!   is a Truck Stop by the end.
//! - **Left alone.** The kit and nothing else for three days: it gets
//!   scruffy and its reputation slips, but it still trades at a profit
//!   every day, is never filthy, and has no pests yet. A new player has
//!   days, not hours, to hire someone.

mod support;

use sim::protocol::clock::{GameClock, TICKS_PER_DAY};
use sim::protocol::economy::{Ledger, Money, Wallet};
use sim::protocol::grime::Cleanliness;
use sim::protocol::jobs::StaffRole;
use sim::protocol::profile::PortProfile;
use sim::protocol::ships::Traffic;
use support::*;

/// What the first days looked like.
#[derive(Debug, Default)]
struct Watch {
    lowest_wallet: Option<Money>,
    lowest_reputation: f32,
    /// At the end of each day: operating profit less hiring, cleanliness,
    /// reputation.
    days: Vec<(Money, u8, f32)>,
    spoiled: u32,
    class: u8,
    traffic: Traffic,
}

/// Runs to the end of game day `days` (the first is from 6:00 to
/// midnight), calling `act` after every tick.
fn watch(
    app: &mut bevy::prelude::App,
    days: u64,
    mut act: impl FnMut(&mut bevy::prelude::App, u64),
) -> Watch {
    let mut watch = Watch {
        lowest_reputation: 100.0,
        ..Watch::default()
    };
    let end = TICKS_PER_DAY * days - TICKS_PER_DAY / 4;
    loop {
        step(app);
        let tick = app.world().resource::<GameClock>().tick;
        act(app, tick);
        let world = app.world();
        let wallet = world.resource::<Wallet>().balance;
        watch.lowest_wallet = Some(watch.lowest_wallet.map_or(wallet, |low| low.min(wallet)));
        watch.lowest_reputation = watch
            .lowest_reputation
            .min(world.resource::<PortProfile>().reputation);
        let ledger = world.resource::<Ledger>();
        if ledger.day as usize == watch.days.len() + 2 {
            let day = &ledger.yesterday;
            let clean = world
                .get_resource::<Cleanliness>()
                .map_or(100, |c| c.rating);
            let reputation = world.resource::<PortProfile>().reputation;
            watch
                .days
                .push((day.operating_profit() - day.hiring, clean, reputation));
        }
        if tick >= end {
            break;
        }
    }
    let world = app.world();
    watch.spoiled = world.resource::<Ledger>().all_time.units_spoiled();
    watch.class = world.resource::<PortProfile>().class.0;
    watch.traffic = world.resource::<Traffic>().clone();
    watch
}

#[test]
fn a_new_game_played_sensibly_never_loses_money() {
    let mut app = server();
    gas_station(&mut app);
    let mut bench = false;
    let mut janitor = false;
    let watch = watch(&mut app, 2, |app, _| {
        if !bench && app.world().resource::<Traffic>().landed > 0 {
            place(app, "bench", 36, 50, 0);
            place(app, "trash_bin", 37, 41, 0);
            bench = true;
        }
        let wallet = app.world().resource::<Wallet>().balance;
        if bench && !janitor && wallet > Money::credits(150 + 3 * 120 + 2_000) {
            assert!(hire(app, StaffRole::Janitor).is_some(), "hired");
            janitor = true;
        }
    });
    eprintln!("played sensibly: {watch:?}");
    assert!(bench && janitor);
    assert_eq!(watch.days.len(), 2, "two whole days");
    for (day, &(profit, clean, _)) in watch.days.iter().enumerate() {
        assert!(profit > Money::ZERO, "day {}: {profit}", day + 1);
        assert!(clean >= 60, "day {}: cleanliness {clean}", day + 1);
    }
    let lowest = watch.lowest_wallet.unwrap();
    assert!(
        lowest > Money::credits(3_000),
        "the wallet never ran low: {lowest}"
    );
    assert!(
        watch.lowest_reputation >= 35.0,
        "{}",
        watch.lowest_reputation
    );
    assert_eq!(watch.spoiled, 0, "no pests yet");
    assert_eq!(watch.traffic.no_fuel + watch.traffic.fuel_too_expensive, 0);
    assert!(watch.class >= 1, "a Truck Stop within two days");
}

#[test]
fn a_bare_gas_station_gets_scruffy_not_ruined_in_its_first_days() {
    let mut app = server();
    gas_station(&mut app);
    let watch = watch(&mut app, 3, |_, _| {});
    eprintln!("left alone: {watch:?}");
    assert_eq!(watch.days.len(), 3, "three whole days");
    for (day, &(profit, clean, _)) in watch.days.iter().enumerate() {
        assert!(profit > Money::ZERO, "day {}: {profit}", day + 1);
        // Scruffy or grubby, never a tip.
        assert!(clean >= 35, "day {}: cleanliness {clean}", day + 1);
    }
    assert!(
        watch.days.last().unwrap().1 < 75,
        "but it does get scruffy: {:?}",
        watch.days
    );
    assert!(
        watch.lowest_reputation >= 25.0,
        "{}",
        watch.lowest_reputation
    );
    assert_eq!(watch.spoiled, 0, "no pests yet");
    assert!(watch.lowest_wallet.unwrap() > Money::credits(3_000));
}
