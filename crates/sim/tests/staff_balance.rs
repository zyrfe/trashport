//! Balance over several game days on the standard truck stop with one
//! janitor: where the money comes from and where it goes. Ignored by
//! default; run with
//!
//! ```text
//! cargo test -p sim --test staff_balance -- --ignored --nocapture
//! ```

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use sim::SimPlugins;
use sim::protocol::build::BuildCommand;
use sim::protocol::clock::TICKS_PER_DAY;
use sim::protocol::coords::{Rotation, TilePos};
use sim::protocol::defs::GameData;
use bevy::ecs::message::Messages;
use sim::protocol::economy::{GoodKind, Ledger, LedgerPeriod, Money, Sold, Wallet};
use sim::protocol::grime::Cleanliness;
use sim::protocol::jobs::StaffRole;
use sim::protocol::peons::{Peon, PeonRole, PeonStatus, StaffCommand, Thought};
use sim::protocol::ships::Traffic;

fn command<M: Message>(app: &mut App, message: M) {
    app.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message,
    });
    app.update();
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

fn split(period: &LedgerPeriod, data: &GameData) -> ((Money, Money), (Money, Money), u32) {
    let mut fuel = (Money::ZERO, Money::ZERO);
    let mut shelves = (Money::ZERO, Money::ZERO);
    let mut items = 0;
    for good in &period.goods {
        let is_fuel = data.good(&good.good).unwrap().kind == GoodKind::Fuel;
        let slot = if is_fuel { &mut fuel } else { &mut shelves };
        slot.0 += good.revenue;
        slot.1 += good.gross_profit();
        if !is_fuel {
            items += good.units_sold;
        }
    }
    (fuel, shelves, items)
}

#[test]
#[ignore]
fn balance_over_several_days() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, SimPlugins));
    app.finish();
    app.cleanup();
    app.update();
    place(&mut app, "landing_pad", 40, 40, 0);
    place(&mut app, "fuel_pump", 52, 43, 0);
    place(&mut app, "fuel_tank", 55, 36, 0);
    place(&mut app, "drink_cabinet", 35, 43, 1);
    place(&mut app, "food_cabinet", 35, 46, 1);
    place(&mut app, "bench", 36, 50, 0);
    place(&mut app, "trash_bin", 37, 41, 0);
    command(
        &mut app,
        StaffCommand::Hire {
            role: StaffRole::Janitor,
        },
    );
    let data = app.world().resource::<GameData>().clone();
    let days: u64 = std::env::var("DAYS").ok().and_then(|d| d.parse().ok()).unwrap_or(5);
    let mut crew = HashSet::new();
    let mut thoughts: HashMap<Thought, u32> = HashMap::new();
    let mut last: HashMap<Entity, Thought> = HashMap::new();
    let mut ratings = Vec::new();
    let mut lowest = app.world().resource::<Wallet>().balance;
    let mut cursor = app.world().resource::<Messages<Sold>>().get_cursor();
    let mut bought: HashMap<Entity, u32> = HashMap::new();
    let mut needs: Vec<(u8, u8)> = Vec::new();
    let mut story: HashMap<Entity, (u64, Vec<Thought>)> = HashMap::new();
    let first_day = TICKS_PER_DAY * 3 / 4;
    for tick in 0..first_day + TICKS_PER_DAY * (days - 1) + 1 {
        app.world_mut().run_schedule(FixedUpdate);
        lowest = lowest.min(app.world().resource::<Wallet>().balance);
        for sold in cursor.read(app.world().resource::<Messages<Sold>>()) {
            if let Some(buyer) = sold.buyer {
                *bought.entry(buyer).or_default() += sold.units;
            }
        }
        let mut peons = app.world_mut().query::<(Entity, &Peon, &PeonStatus)>();
        for (entity, peon, status) in peons.iter(app.world()) {
            if matches!(peon.role, PeonRole::Crew { .. }) {
                if crew.insert(entity) {
                    needs.push((status.needs.thirst, status.needs.hunger));
                }
                if let Some(t) = status.thought
                    && last.get(&entity) != Some(&t)
                {
                    *thoughts.entry(t).or_default() += 1;
                    last.insert(entity, t);
                    story.entry(entity).or_insert((tick, Vec::new())).1.push(t);
                }
            }
        }
        if tick.is_multiple_of(300)
            && let Some(c) = app.world().get_resource::<Cleanliness>()
        {
            ratings.push(c.rating);
        }
        if tick >= first_day && (tick - first_day).is_multiple_of(TICKS_PER_DAY) {
            let ledger = app.world().resource::<Ledger>().clone();
            let day1 = &ledger.yesterday;
            let (fuel, shelves, items) = split(day1, &data);
            eprintln!(
                "day {}: fuel {} (gp {}), cabinets {} (gp {}, {} items, {:.0}%), fees {}, wages {}, \
                 hiring {}, operating profit {}, less hiring {}",
                ledger.day - 1,
                fuel.0,
                fuel.1,
                shelves.0,
                shelves.1,
                items,
                shelves.1.0 as f64 * 100.0 / (fuel.1 + shelves.1).0.max(1) as f64,
                day1.landing_fees,
                day1.wages,
                day1.hiring,
                day1.operating_profit(),
                day1.operating_profit() - day1.hiring,
            );
        }
    }
    let ledger = app.world().resource::<Ledger>().clone();
    let all = &ledger.all_time;
    let traffic = app.world().resource::<Traffic>().clone();
    let (fuel, shelves, items) = split(all, &data);
    eprintln!(
        "{days} days: {} ships landed, {} turned away, {} crew, {} items ({:.2} per crew); \
         fuel {} (gp {}), cabinets {} (gp {}, {:.0}% of gp); fees {}, wages {}, operating profit \
         {} ({} a day); lowest wallet {}",
        traffic.landed,
        traffic.turned_away,
        crew.len(),
        items,
        items as f64 / crew.len().max(1) as f64,
        fuel.0,
        fuel.1,
        shelves.0,
        shelves.1,
        shelves.1.0 as f64 * 100.0 / (fuel.1 + shelves.1).0.max(1) as f64,
        all.landing_fees,
        all.wages,
        all.operating_profit(),
        Money(all.operating_profit().0 / days as i64),
        lowest,
    );
    let mut thoughts: Vec<_> = thoughts.into_iter().collect();
    thoughts.sort();
    eprintln!("thoughts: {thoughts:?}");
    let mut histogram = [0u32; 6];
    for entity in &crew {
        histogram[(bought.get(entity).copied().unwrap_or(0) as usize).min(5)] += 1;
    }
    eprintln!("crew by items bought (0, 1, 2, ...): {histogram:?}");
    let mut empty: Vec<_> = crew
        .iter()
        .filter(|e| !bought.contains_key(e))
        .map(|e| story.get(e).cloned().unwrap_or_default())
        .collect();
    empty.sort_by_key(|(t, _)| *t);
    for (tick, thoughts) in empty.iter().take(12) {
        eprintln!("  nothing bought, arrived {tick}: {thoughts:?}");
    }
    let wanting = |n: &(u8, u8)| (n.0 >= 45) as u32 + (n.1 >= 45) as u32 + (n.0 >= 95) as u32 + (n.1 >= 95) as u32;
    eprintln!(
        "wanted on arrival: {:.2} items per crew",
        needs.iter().map(wanting).sum::<u32>() as f64 / needs.len().max(1) as f64
    );
    eprintln!("cleanliness: {ratings:?}");
    for good in &all.goods {
        eprintln!(
            "  {:<14} {:>5} sold {:>4} refused",
            good.good, good.units_sold, good.refused
        );
    }
}
