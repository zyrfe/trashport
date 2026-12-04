//! Shared helpers for the scenario and guide tests: a server that starts a
//! scenario, real commands, the inherited station's tiles, a scripted
//! player who fixes its problems, and the day-by-day books of a run.
//!
//! Each test file that uses it says `mod scenario_support;`.

#![allow(dead_code)]

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use sim::SimPlugins;
use sim::build::ObjectIndex;
use sim::protocol::build::BuildCommand;
use sim::protocol::clock::GameClock;
use sim::protocol::coords::{Rotation, TilePos, TileRect, Vertex, WallRun};
use sim::protocol::defs::GameData;
use sim::protocol::economy::{
    EconomyCommand, GoodKind, Ledger, LedgerPeriod, Money, PortSettings, Stock, Wallet,
};
use sim::protocol::grime::Cleanliness;
use sim::protocol::guide::{GuideState, StepState};
use sim::protocol::jobs::StaffRole;
use sim::protocol::peons::{Peon, PeonMotion, PeonStatus, StaffCommand, StaffRoster, Thought};
use sim::protocol::pests::Nest;
use sim::protocol::profile::PortProfile;
use sim::protocol::research::{Funding, ResearchCommand};
use sim::protocol::rooms::{Room, RoomCommand, RoomStatus};
use sim::protocol::ships::Traffic;
use sim::protocol::site::Site;
use sim::scenario::StartingScenario;

/// A server that has started `choice`: Startup and the first frame run, no
/// tick yet.
pub fn new_game(choice: StartingScenario) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, SimPlugins));
    app.insert_resource(choice);
    app.finish();
    app.cleanup();
    app.update();
    app
}

/// The inherited station, with the guide.
pub fn inherited() -> App {
    new_game(StartingScenario::inherited_station())
}

/// Sends one command from the server's own client and runs a frame.
pub fn command<M: Message>(app: &mut App, message: M) {
    app.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message,
    });
    app.update();
}

/// One tick, then a frame.
pub fn step(app: &mut App) {
    app.world_mut().run_schedule(FixedUpdate);
    app.update();
}

pub fn now(app: &App) -> u64 {
    app.world().resource::<GameClock>().tick
}

pub fn wallet(app: &App) -> Money {
    app.world().resource::<Wallet>().balance
}

/// The scenario's anchor: the start focus, rounded down.
pub fn anchor(app: &App) -> TilePos {
    let site = app.world().resource::<Site>();
    TilePos::new(
        site.start_focus.0.floor() as i32,
        site.start_focus.1.floor() as i32,
        0,
    )
}

/// A tile relative to the anchor.
pub fn at(app: &App, x: i32, z: i32) -> TilePos {
    anchor(app).offset(x, z)
}

// The inherited station, relative to its anchor (scenarios.ron).
pub const PAD: (i32, i32) = (5, -10);
pub const TANK: (i32, i32) = (19, -8);
pub const DRINKS: (i32, i32) = (-6, -5);
pub const FOOD: (i32, i32) = (-6, -3);
/// The toilet block's floor, corner to corner, and its parts.
pub const TOILETS: ((i32, i32), (i32, i32)) = ((-1, -11), (1, -9));
pub const STALL: (i32, i32) = (-1, -11);
/// The two heaps of rubble, half in and half out across the line x = 2.
pub const RUBBLE: [(i32, i32); 2] = [(1, -11), (1, -10)];
/// The sliding hatch: the south edge of tile (0, -9).
pub const HATCH: (i32, i32) = (0, -8);
pub const BIN: (i32, i32) = (0, 2);
/// The shed's floor, corner to corner.
pub const SHED: ((i32, i32), (i32, i32)) = ((-6, -6), (-2, -2));
/// Where the pad's crew ramp lets crews down, a tile on the pad.
pub const RAMP: (i32, i32) = (7, -5);

pub fn entity_at(app: &App, (x, z): (i32, i32)) -> Entity {
    app.world()
        .resource::<ObjectIndex>()
        .top_at(at(app, x, z))
        .unwrap_or_else(|| panic!("an object at ({x}, {z})"))
}

pub fn stock_at(app: &App, spot: (i32, i32)) -> Stock {
    app.world()
        .get::<Stock>(entity_at(app, spot))
        .cloned()
        .expect("it sells something")
}

pub fn guide(app: &App) -> &GuideState {
    app.world().resource::<GuideState>()
}

pub fn step_state(app: &App, id: &str) -> StepState {
    guide(app)
        .step(id)
        .unwrap_or_else(|| panic!("a step `{id}`"))
        .state
}

/// Runs ticks until `id` is done; returns the ticks it took, or panics
/// after `limit`.
pub fn until_done(app: &mut App, id: &str, limit: u64, log: &mut DayLog) -> u64 {
    let start = now(app);
    while step_state(app, id) != StepState::Done {
        assert!(
            now(app) - start < limit,
            "`{id}` not done in {limit} ticks: {:?}",
            guide(app).step(id)
        );
        step(app);
        log.watch(app);
    }
    now(app) - start
}

/// Runs `ticks` ticks.
pub fn run(app: &mut App, ticks: u64, log: &mut DayLog) {
    for _ in 0..ticks {
        step(app);
        log.watch(app);
    }
}

/// Runs until the day `day` has finished.
pub fn run_to_end_of_day(app: &mut App, day: u64, log: &mut DayLog) {
    while log.days.len() < day as usize {
        step(app);
        log.watch(app);
    }
}

// ---------------------------------------------------------------------------
// The day-by-day books

/// One finished game day.
#[derive(Clone, Debug)]
pub struct DayRow {
    pub day: u64,
    pub period: LedgerPeriod,
    pub landed: u32,
    pub refuelled: u32,
    pub short_of_fuel: u32,
    pub no_fuel: u32,
    pub litres: u64,
    pub cleanliness: u8,
    pub reputation: f32,
    pub class: u8,
    pub wallet: Money,
}

impl DayRow {
    pub fn profit(&self) -> Money {
        self.period.operating_profit()
    }

    pub fn units_sold(&self, data: &GameData, kind: GoodKind) -> u32 {
        self.period
            .goods
            .iter()
            .filter(|g| data.good(&g.good).is_some_and(|d| d.kind == kind))
            .map(|g| g.units_sold)
            .sum()
    }

    pub fn refused(&self, data: &GameData, kind: GoodKind) -> u32 {
        self.period
            .goods
            .iter()
            .filter(|g| data.good(&g.good).is_some_and(|d| d.kind == kind))
            .map(|g| g.refused)
            .sum()
    }
}

/// Watches a run: a row for each finished day, and the crews' thoughts.
#[derive(Default)]
pub struct DayLog {
    pub days: Vec<DayRow>,
    seen: Traffic,
    /// Customers who thought "too expensive", counted once a thought.
    pub too_expensive: u32,
    thoughts: std::collections::HashMap<Entity, u64>,
}

impl DayLog {
    pub fn watch(&mut self, app: &mut App) {
        let world = app.world_mut();
        let mut peons = world.query::<(Entity, &Peon, &PeonStatus)>();
        for (entity, peon, status) in peons.iter(world) {
            if peon.role.is_customer()
                && status.thought == Some(Thought::TooExpensive)
                && self.thoughts.get(&entity) != Some(&status.thought_started)
            {
                self.thoughts.insert(entity, status.thought_started);
                self.too_expensive += 1;
            }
        }
        let ledger = world.resource::<Ledger>();
        if ledger.day as usize != self.days.len() + 2 {
            return;
        }
        let traffic = world.resource::<Traffic>().clone();
        let profile = world.resource::<PortProfile>();
        let seen = &self.seen;
        self.days.push(DayRow {
            day: ledger.day - 1,
            period: ledger.yesterday.clone(),
            landed: traffic.landed - seen.landed,
            refuelled: traffic.refuelled - seen.refuelled,
            short_of_fuel: traffic.short_of_fuel - seen.short_of_fuel,
            no_fuel: traffic.no_fuel - seen.no_fuel,
            litres: traffic.litres_sold - seen.litres_sold,
            cleanliness: world
                .get_resource::<Cleanliness>()
                .map_or(100, |c| c.rating),
            reputation: profile.reputation,
            class: profile.class.0,
            wallet: world.resource::<Wallet>().balance,
        });
        self.seen = traffic;
    }

    pub fn print(&self, label: &str) {
        eprintln!("{label}:");
        eprintln!(
            "  day ships served short none litres | revenue    fees   wages | op profit  net cash | clean  rep class  wallet"
        );
        for d in &self.days {
            let p = &d.period;
            eprintln!(
                "  {:>3} {:>5} {:>6} {:>5} {:>4} {:>6} | {:>7} {:>7} {:>7} | {:>9} {:>9} | {:>5} {:>4.0} {:>5} {:>7}",
                d.day,
                d.landed,
                d.refuelled,
                d.short_of_fuel,
                d.no_fuel,
                d.litres,
                p.revenue().whole(),
                p.landing_fees.whole(),
                p.wages.whole(),
                p.operating_profit().whole(),
                p.net_cash().whole(),
                d.cleanliness,
                d.reputation,
                d.class,
                d.wallet.whole(),
            );
        }
    }
}

/// The toilet block's room: its name and status.
pub fn toilet_block(app: &mut App) -> (String, RoomStatus) {
    let world = app.world_mut();
    let mut rooms = world.query::<(&Room, &RoomStatus)>();
    let (room, status) = rooms
        .iter(world)
        .find(|(room, _)| room.kind == "restroom")
        .expect("the toilet block is a room");
    (room.name.clone(), status.clone())
}

/// Customers standing inside the toilet block right now.
pub fn customers_in_toilets(app: &mut App) -> usize {
    let ((x0, z0), (x1, z1)) = TOILETS;
    let (a, b) = (at(app, x0, z0), at(app, x1, z1));
    let world = app.world_mut();
    let mut peons = world.query::<(&Peon, &PeonMotion)>();
    peons
        .iter(world)
        .filter(|(peon, motion)| {
            let (x, z) = (motion.pos.x.floor() as i32, motion.pos.z.floor() as i32);
            peon.role.is_customer() && (a.x..=b.x).contains(&x) && (a.z..=b.z).contains(&z)
        })
        .count()
}

/// Whether the port is open.
pub fn is_open(app: &App) -> bool {
    app.world().resource::<PortSettings>().open
}

pub fn nests(app: &mut App) -> usize {
    let world = app.world_mut();
    world.query::<&Nest>().iter(world).count()
}

// ---------------------------------------------------------------------------
// The scripted player

/// Turns the tank's auto-restock on and orders a fill now.
pub fn fix_fuel(app: &mut App) {
    let tank = at(app, TANK.0, TANK.1);
    command(
        app,
        EconomyCommand::SetAutoRestock {
            object: tank,
            slot: 0,
            enabled: true,
        },
    );
    // Auto-restock orders on the next tick; ordering now as well is refused
    // only if that has already happened.
    command(
        app,
        EconomyCommand::RestockNow {
            object: tank,
            slot: 0,
            units: None,
        },
    );
}

/// Prices every drink in the shed's cabinet at its fair price.
pub fn fix_drinks(app: &mut App) {
    let data = app.world().resource::<GameData>().clone();
    let cabinet = at(app, DRINKS.0, DRINKS.1);
    let stock = stock_at(app, DRINKS);
    for (slot, shelf) in stock.slots.iter().enumerate() {
        let fair = data.good(&shelf.good).unwrap().fair_price;
        command(
            app,
            EconomyCommand::SetPrice {
                object: cabinet,
                slot,
                price: fair,
            },
        );
    }
}

/// Hires one of `role`, asserting it worked.
pub fn hire(app: &mut App, role: StaffRole) {
    let before = app.world().resource::<StaffRoster>().count(role);
    command(app, StaffCommand::Hire { role });
    step(app);
    assert_eq!(
        app.world().resource::<StaffRoster>().count(role),
        before + 1,
        "hired a {role:?}"
    );
}

/// Bulldozes both heaps of rubble lying across the toilet block's hole.
pub fn clear_rubble(app: &mut App) {
    for (x, z) in RUBBLE {
        let tile = at(app, x, z);
        command(app, BuildCommand::RemoveObject { tile });
    }
}

/// Walls up the toilet block's east side, the line x = 2, as a player
/// drags the wall tool along it.
pub fn patch_wall(app: &mut App) {
    let data = app.world().resource::<GameData>().clone();
    let a = at(app, 2, TOILETS.0.1);
    command(
        app,
        BuildCommand::PlaceWalls {
            run: WallRun::between(Vertex::new(a.x, a.z, 0), Vertex::new(a.x, a.z + 3, 0)),
            wall: data.wall_id("corrugated").expect("corrugated walls"),
        },
    );
}

/// Turns the sign on the door.
pub fn set_open(app: &mut App, open: bool) {
    command(app, EconomyCommand::SetOpen { open });
}

pub fn place(app: &mut App, def: &str, (x, z): (i32, i32), turns: u8) {
    let before = app.world().resource::<ObjectIndex>().len();
    let origin = at(app, x, z);
    command(
        app,
        BuildCommand::PlaceObject {
            def: def.into(),
            origin,
            rotation: Rotation::quarter_turns(turns),
        },
    );
    assert!(
        app.world().resource::<ObjectIndex>().len() > before,
        "{def} at ({x}, {z}) was built"
    );
}

/// Where the scripted player puts the Tinkering Bench: on the apron.
pub const BENCH: (i32, i32) = (3, -6);

pub fn build_bench(app: &mut App) {
    place(app, "research_bench", BENCH, 0);
}

/// Chooses the cheapest project and keeps funding at normal.
pub fn fund_research(app: &mut App) {
    command(app, ResearchCommand::SetFunding(Funding::Normal));
    command(app, ResearchCommand::SetActive(Some("help_wanted".into())));
}

/// A snack bar over the shed floor, a counter in front of the cabinets, and
/// a clerk.
pub fn build_snack_bar(app: &mut App) {
    let ((x0, z0), (x1, z1)) = SHED;
    let rect = TileRect::from_corners(at(app, x0, z0), at(app, x1, z1));
    command(
        app,
        RoomCommand::Designate {
            rect,
            kind: "snack_bar".into(),
            name: None,
        },
    );
    // Turned to face the open front: customers on its east side, the clerk
    // between it and the cabinets.
    place(app, "service_counter", (-4, -5), 1);
    hire(app, StaffRole::Clerk);
}

/// A second pad south of the first, with its pump by its fuel point.
pub const SECOND_PAD: (i32, i32) = (5, 4);

pub fn build_second_pad(app: &mut App) {
    place(app, "landing_pad", SECOND_PAD, 0);
    place(app, "fuel_pump", (SECOND_PAD.0 + 12, SECOND_PAD.1 + 3), 3);
}
