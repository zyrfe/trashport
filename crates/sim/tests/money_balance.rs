//! Ten game days of the standard ports on the real data, through real
//! commands, from a new game: a bare gas station (the kit, and from day 4
//! the technician wear makes a must); a truck stop with a janitor and, from
//! day 4, a technician; a small promenade (two pads, and a diner, a snack
//! bar, a shop, a restroom and a lounge on a concourse, with a cook, two
//! clerks, three janitors and a technician); and a grand promenade (a
//! third pad, a second row of bays with a big diner, and twice the staff).
//! Prints a day-by-day table for each, and checks that each step up earns
//! clearly more than the one before, that the promenade earns its building
//! back, and that each one neglected does worse.
//!
//! The ten-day runs are slow, so ignored by default; run in release:
//!
//! ```text
//! cargo test --release -p sim --test money_balance -- --ignored --nocapture
//! ```
//!
//! `DAYS=n` runs `n` days instead of ten. A short version, three days,
//! runs every time and checks the direction only.

mod support;

use sim::protocol::economy::{GoodKind, Money};
use support::*;

/// Runs the ports at once, one thread each, and reports each.
fn run_all(ports: &[Port], days: u64) -> Vec<Run> {
    let runs: Vec<std::thread::JoinHandle<Run>> = ports
        .iter()
        .map(|&port| std::thread::spawn(move || run(port, days)))
        .collect();
    let runs: Vec<Run> = runs
        .into_iter()
        .map(|run| run.join().expect("the run finished"))
        .collect();
    for run in &runs {
        report(run);
    }
    runs
}

fn summary(runs: &[Run]) {
    let base = daily_profit(&runs[0]);
    for run in runs {
        let profit = daily_profit(run);
        let passengers: u32 = run.days.iter().map(|d| d.passengers).sum();
        let landed: u32 = run.days.iter().map(|d| d.landed).sum();
        let away: u32 = run.days.iter().map(|d| d.turned_away).sum();
        eprintln!(
            "{:<16} {:>7} a day ({:.2}x the gas station), {landed} landed, {away} turned away, \
             {passengers} passengers, wages {} a day, set-up {}",
            run.label,
            profit.whole(),
            profit.0 as f64 / base.0.max(1) as f64,
            Money(run.ledger.all_time.wages.0 / run.days.len().max(1) as i64).whole(),
            run.setup.whole(),
        );
    }
}

/// Gross profit from fuel as a share of all gross profit.
fn fuel_share(run: &Run) -> f64 {
    let data = sim::content::load_game_data(&sim::content::find_assets_root().unwrap()).unwrap();
    let all = &run.ledger.all_time;
    let fuel: i64 = all
        .goods
        .iter()
        .filter(|g| data.good(&g.good).is_some_and(|d| d.kind == GoodKind::Fuel))
        .map(|g| g.gross_profit().0)
        .sum();
    fuel as f64 / all.gross_profit().0.max(1) as f64
}

/// Share of the ships that wanted to land that were turned away.
fn turned_away_share(run: &Run) -> f64 {
    let landed: u32 = run.days.iter().map(|d| d.landed).sum();
    let away: u32 = run.days.iter().map(|d| d.turned_away).sum();
    away as f64 / (landed + away).max(1) as f64
}

fn ratio(a: Money, b: Money) -> f64 {
    a.0 as f64 / b.0.max(1) as f64
}

/// Each step up earns clearly more than the one before, by more than any
/// difference between runs (there is none: runs repeat): a truck stop half
/// as much again as a gas station, a promenade two and a half times a gas
/// station and well over a truck stop, and a grand promenade more again.
/// The promenade earns back what it cost beyond a truck stop within about
/// fifteen days; its staff pay for themselves several times over; fuel is
/// most of a gas station's living and a minority of a promenade's; and a
/// one-pad truck stop turns ships away, the sign that it wants a second.
#[test]
#[ignore = "ten game days of four ports: run in release with --ignored"]
fn each_step_up_earns_clearly_more_over_ten_days() {
    let days = days_or(10);
    let runs = run_all(&[GAS_STATION, TRUCK_STOP, PROMENADE, GRAND_PROMENADE], days);
    summary(&runs);
    let [gas, truck, prom, grand] = &runs[..] else {
        unreachable!()
    };
    let (g, t, p, gp) = (
        daily_profit(gas),
        daily_profit(truck),
        daily_profit(prom),
        daily_profit(grand),
    );
    assert!(g > Money::ZERO, "a gas station makes a living: {g}");
    assert!(ratio(t, g) >= 1.5, "truck stop {t} vs gas station {g}");
    assert!(ratio(p, g) >= 2.5, "promenade {p} vs gas station {g}");
    assert!(ratio(p, t) >= 1.6, "promenade {p} vs truck stop {t}");
    assert!(
        ratio(gp, p) >= 1.15,
        "grand promenade {gp} vs promenade {p}"
    );
    // What the promenade cost beyond a truck stop, earned back.
    let payback = payback_days(prom, prom.setup - truck.setup, t);
    eprintln!(
        "promenade pays back its extra {} in {payback:.1} days, and all of its {} in {:.1}",
        (prom.setup - truck.setup).whole(),
        prom.setup.whole(),
        prom.setup.0 as f64 / p.0 as f64
    );
    assert!(payback <= 15.0, "pays back in {payback:.1} days");
    // Fuel: the gas station's living, a minority of the promenade's.
    assert!(
        fuel_share(gas) > 0.7,
        "gas station fuel {:.2}",
        fuel_share(gas)
    );
    assert!(
        fuel_share(prom) < 0.5,
        "promenade fuel {:.2}",
        fuel_share(prom)
    );
    assert!(
        fuel_share(prom) > 0.15,
        "but still real: {:.2}",
        fuel_share(prom)
    );
    // A busy bay's staff pay for themselves several times over.
    for (name, kind, books) in &prom.rooms {
        let p = &books.all_time;
        if p.wages > Money::ZERO {
            assert!(
                p.gross_profit().0 >= p.wages.0 * 5 / 2,
                "{name} ({kind}) earns {} on {} of wages",
                p.gross_profit(),
                p.wages
            );
        }
    }
    // One pad at a truck stop is too few once buses come: a good share of
    // ships go elsewhere, fewer once there is a second pad.
    assert!(
        turned_away_share(truck) > 0.2,
        "{:.2}",
        turned_away_share(truck)
    );
    assert!(turned_away_share(prom) < turned_away_share(truck));
    // More to see brings more buses.
    let passengers = |run: &Run| run.days.iter().map(|d| d.passengers).sum::<u32>();
    assert!(passengers(prom) as f64 > passengers(truck) as f64 * 1.4);
    assert!(passengers(grand) > passengers(prom));
}

/// Growing needs managing, not just money: each port neglected does
/// worse. A gas station with nobody to mend its pump, a truck stop with
/// nobody to clean, a promenade whose bays nobody serves or nobody cleans.
#[test]
#[ignore = "ten game days of four ports: run in release with --ignored"]
fn neglected_ports_do_worse_over_ten_days() {
    let days = days_or(10);
    let runs = run_all(
        &[
            GAS_STATION,
            GAS_STATION_NO_TECHNICIAN,
            TRUCK_STOP,
            TRUCK_STOP_NO_JANITOR,
            PROMENADE,
            PROMENADE_UNSTAFFED,
            PROMENADE_NO_JANITOR,
        ],
        days,
    );
    summary(&runs);
    let profit: Vec<Money> = runs.iter().map(daily_profit).collect();
    let [
        gas,
        gas_alone,
        truck,
        truck_dirty,
        prom,
        prom_empty,
        prom_dirty,
    ] = profit[..]
    else {
        unreachable!()
    };
    assert!(
        ratio(gas_alone, gas) < 0.7,
        "no technician: {gas_alone} vs {gas}"
    );
    assert!(
        ratio(truck_dirty, truck) < 0.9,
        "no janitor: {truck_dirty} vs {truck}"
    );
    assert!(
        ratio(prom_empty, prom) < 0.6,
        "unstaffed: {prom_empty} vs {prom}"
    );
    assert!(
        prom_empty < truck,
        "an unstaffed promenade is worse than a truck stop"
    );
    assert!(
        ratio(prom_dirty, prom) < 0.6,
        "no janitors: {prom_dirty} vs {prom}"
    );
}

/// The short version, every time: three days, which way each step goes.
#[test]
fn each_step_up_earns_more_in_the_first_days() {
    let runs = run_all(
        &[
            GAS_STATION,
            TRUCK_STOP,
            PROMENADE,
            GRAND_PROMENADE,
            PROMENADE_UNSTAFFED,
        ],
        3,
    );
    summary(&runs);
    let profit: Vec<Money> = runs.iter().map(daily_profit).collect();
    let [gas, truck, prom, grand, prom_empty] = profit[..] else {
        unreachable!()
    };
    assert!(gas > Money::ZERO);
    assert!(truck > gas, "truck stop {truck} vs gas station {gas}");
    assert!(prom > truck, "promenade {prom} vs truck stop {truck}");
    assert!(grand > prom, "grand promenade {grand} vs promenade {prom}");
    assert!(prom_empty < prom, "unstaffed {prom_empty} vs {prom}");
}

/// One port, named by `PORT` (gas, truck, promenade, grand), for tuning.
#[test]
#[ignore = "one port for tuning: PORT=promenade, run in release with --ignored"]
fn one_port() {
    let port = match std::env::var("PORT").as_deref() {
        Ok("gas") => GAS_STATION,
        Ok("truck") => TRUCK_STOP,
        Ok("grand") => GRAND_PROMENADE,
        Ok("gas-no-tech") => GAS_STATION_NO_TECHNICIAN,
        Ok("truck-no-janitor") => TRUCK_STOP_NO_JANITOR,
        Ok("promenade-unstaffed") => PROMENADE_UNSTAFFED,
        Ok("promenade-no-janitor") => PROMENADE_NO_JANITOR,
        _ => PROMENADE,
    };
    let seed = std::env::var("SEED")
        .ok()
        .and_then(|s| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok())
        .unwrap_or(0);
    let run = run_seeded(port, days_or(10), seed);
    report(&run);
    summary(&[run]);
}

/// Every port and its neglected twin, at once, for tuning.
#[test]
#[ignore = "eight ports: run in release with --ignored"]
fn the_whole_table() {
    let days = days_or(10);
    let runs = run_all(
        &[
            GAS_STATION,
            TRUCK_STOP,
            PROMENADE,
            GRAND_PROMENADE,
            GAS_STATION_NO_TECHNICIAN,
            TRUCK_STOP_NO_JANITOR,
            PROMENADE_UNSTAFFED,
            PROMENADE_NO_JANITOR,
        ],
        days,
    );
    summary(&runs);
}

/// The same four ports with different luck: every random source reseeded.
/// Prints each port's profit a day under each seed and the ratios, and
/// checks the step-ups hold under each: they are bigger than luck moves
/// them.
#[test]
#[ignore = "four ports under three seeds: run in release with --ignored"]
fn the_step_ups_hold_whatever_the_luck() {
    let days = days_or(10);
    let seeds = [0u64, 0x1234_5678, 0xdead_beef];
    let ports = [GAS_STATION, TRUCK_STOP, PROMENADE, GRAND_PROMENADE];
    let handles: Vec<_> = seeds
        .iter()
        .flat_map(|&seed| {
            ports.iter().map(move |&port| {
                std::thread::spawn(move || daily_profit(&run_seeded(port, days, seed)))
            })
        })
        .collect();
    let profits: Vec<Money> = handles
        .into_iter()
        .map(|handle| handle.join().expect("the run finished"))
        .collect();
    for (i, seed) in seeds.iter().enumerate() {
        let [g, t, p, gp] = profits[i * 4..i * 4 + 4] else {
            unreachable!()
        };
        eprintln!(
            "seed {seed:#x}: gas {} truck {} ({:.2}x) promenade {} ({:.2}x gas, {:.2}x truck) \
             grand {} ({:.2}x promenade)",
            g.whole(),
            t.whole(),
            ratio(t, g),
            p.whole(),
            ratio(p, g),
            ratio(p, t),
            gp.whole(),
            ratio(gp, p)
        );
        assert!(ratio(t, g) >= 1.5, "seed {seed:#x}");
        assert!(ratio(p, g) >= 2.5, "seed {seed:#x}");
        assert!(ratio(p, t) >= 1.6, "seed {seed:#x}");
        assert!(ratio(gp, p) >= 1.15, "seed {seed:#x}");
    }
}
