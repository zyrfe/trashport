//! The standard ports a game grows through, scripted with real commands:
//! a gas station, a truck stop, a promenade, a grand promenade and the
//! promenade with a back kitchen behind its diner, and the
//! inherited station a new game starts with. Used by the simulation's
//! multi-day tests and by the `slots` tool, which saves them as ready-made
//! bases (`cargo run -p server --bin slots -- make promenade --days 5`).
//!
//! Every script builds on a fresh headless server from [`server`] (or
//! [`server_with`]), with commands sent from the server's own client.

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use sim::SimPlugins;
use sim::build::ObjectIndex;
use sim::protocol::build::{BuildCommand, FloorId, WallId};
use sim::protocol::clock::GameClock;
use sim::protocol::coords::{Rotation, TilePos, TileRect};
use sim::protocol::economy::{Ledger, Money, Wallet};
use sim::protocol::jobs::StaffRole;
use sim::protocol::peons::{StaffCommand, StaffId, StaffRoster};
use sim::protocol::rooms::{Doorway, RoomCommand, RoomId, Side, bay_walls};
use sim::rooms::RoomMap;
use sim::scenario::StartingScenario;

/// A headless server with no transport, its first frame run.
pub fn server() -> App {
    server_with(|_| {})
}

/// As [`server`], calling `configure` before the first frame: to choose a
/// scenario, seed the random sources or load a save.
pub fn server_with(configure: impl FnOnce(&mut App)) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, SimPlugins));
    configure(&mut app);
    app.finish();
    app.cleanup();
    app.update();
    app
}

/// Sends one command from the server's own client and runs a frame.
pub fn command<M: Message>(app: &mut App, message: M) {
    app.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message,
    });
    app.update();
}

/// Places an object, asserting it was built.
pub fn place(app: &mut App, def: &str, x: i32, z: i32, turns: u8) {
    assert!(
        try_place(app, def, x, z, turns),
        "{def} at ({x}, {z}) was built"
    );
}

/// Places an object; says whether it was built.
pub fn try_place(app: &mut App, def: &str, x: i32, z: i32, turns: u8) -> bool {
    let before = app.world().resource::<ObjectIndex>().len();
    command(
        app,
        BuildCommand::PlaceObject {
            def: def.into(),
            origin: TilePos::new(x, z, 0),
            rotation: Rotation::quarter_turns(turns),
        },
    );
    app.world().resource::<ObjectIndex>().len() > before
}

pub fn rect(x0: i32, z0: i32, x1: i32, z1: i32) -> TileRect {
    TileRect::from_corners(TilePos::new(x0, z0, 0), TilePos::new(x1, z1, 0))
}

/// Hires one staff member of `role` and returns their id, if hired.
pub fn hire(app: &mut App, role: StaffRole) -> Option<StaffId> {
    let before = app.world().resource::<StaffRoster>().staff.len();
    command(app, StaffCommand::Hire { role });
    // The roster is published by the peons' tick; read the payroll's last id.
    let mut query = app.world_mut().query::<&sim::peons::Staff>();
    let world = app.world();
    let hired = query.iter(world).count() > before;
    hired
        .then(|| query.iter(world).map(|staff| staff.id).max())
        .flatten()
}

/// Puts a clerk or cook to work in `room`.
pub fn assign(app: &mut App, staff: StaffId, room: RoomId) {
    command(app, StaffCommand::Assign { staff, room });
}

/// The room at a tile.
pub fn room_at(app: &App, x: i32, z: i32) -> RoomId {
    app.world()
        .resource::<RoomMap>()
        .at(TilePos::new(x, z, 0))
        .unwrap_or_else(|| panic!("a room at ({x}, {z})"))
}

pub fn designate(app: &mut App, kind: &str, rect: TileRect) {
    command(
        app,
        RoomCommand::Designate {
            rect,
            kind: kind.into(),
            name: None,
        },
    );
}

/// One tick, then a frame: with no player the game is paused, so the frame
/// runs no ticks of its own, only what a frame does around them (rooms
/// follow their staff and objects in `PostUpdate`).
pub fn step(app: &mut App) {
    app.world_mut().run_schedule(FixedUpdate);
    app.update();
}

// ---------------------------------------------------------------------------
// The standard ports

/// A pad, a pump by its fuel socket, a tank and a drink cabinet by the
/// crew ramp. The layout of `truck_stop.rs`.
pub fn gas_station(app: &mut App) {
    place(app, "landing_pad", 40, 40, 0);
    place(app, "fuel_pump", 52, 43, 0);
    place(app, "fuel_tank", 55, 36, 0);
    place(app, "drink_cabinet", 35, 43, 1);
}

/// The gas station plus a food cabinet, a bench, a bin and a janitor.
pub fn truck_stop(app: &mut App) {
    gas_station(app);
    place(app, "food_cabinet", 35, 46, 1);
    place(app, "bench", 36, 50, 0);
    place(app, "trash_bin", 37, 41, 0);
    hire(app, StaffRole::Janitor);
}

/// The truck stop with nobody to clean it.
pub fn truck_stop_unstaffed(app: &mut App) {
    gas_station(app);
    place(app, "food_cabinet", 35, 46, 1);
    place(app, "bench", 36, 50, 0);
    place(app, "trash_bin", 37, 41, 0);
}

/// The concourse and the north row of bays shared by both promenades: two
/// pads with pumps and a tank, and a concourse running west from the first
/// pad's crew ramp with open-fronted bays on its north side facing onto it
/// (a shop, a diner, a snack bar, a lounge) and an enclosed restroom. The
/// snack bar does the cabinets' work, so there are no loose ones. The diner
/// and snack bar have a bin each, where their customers eat.
fn promenade_row(app: &mut App) {
    place(app, "landing_pad", 40, 40, 0);
    place(app, "fuel_pump", 52, 43, 0);
    place(app, "fuel_tank", 55, 36, 0);
    place(app, "landing_pad", 40, 56, 0);
    place(app, "fuel_pump", 52, 59, 0);
    command(
        app,
        BuildCommand::PlaceFloor {
            rect: rect(10, 38, 39, 49),
            floor: FloorId(1),
        },
    );
    let restroom = rect(34, 40, 37, 43);
    for wall in bay_walls(
        restroom,
        WallId(1),
        &[],
        Some(Doorway {
            side: Side::South,
            offset: 1,
            width: 1,
        }),
    ) {
        command(app, wall);
    }
    for (kind, bay) in [
        ("shop", rect(12, 38, 16, 43)),
        ("diner", rect(17, 38, 23, 43)),
        ("snack_bar", rect(24, 38, 27, 43)),
        ("lounge", rect(28, 38, 32, 43)),
        ("restroom", restroom),
    ] {
        designate(app, kind, bay);
    }
    // Shop: a counter near the front, shelves and a rack at the back.
    place(app, "service_counter", 13, 41, 0);
    place(app, "shop_shelf", 12, 38, 0);
    place(app, "shop_shelf", 15, 38, 0);
    place(app, "display_rack", 12, 40, 0);
    place(app, "sign_shop", 16, 41, 0);
    // Diner: grill at the back, counter, two tables, a plant.
    place(app, "grill_unit", 17, 38, 0);
    place(app, "service_counter", 18, 41, 0);
    place(app, "table_set", 20, 38, 0);
    place(app, "table_set", 20, 41, 0);
    place(app, "planter", 23, 38, 0);
    place(app, "trash_bin", 23, 41, 0);
    // Snack bar: cabinets at the back, a counter in front, a bin.
    place(app, "drink_cabinet", 24, 38, 0);
    place(app, "food_cabinet", 26, 38, 0);
    place(app, "service_counter", 25, 41, 0);
    place(app, "trash_bin", 24, 42, 0);
    // Lounge: a sofa, a bench, a plant and a jukebox.
    place(app, "sofa", 28, 38, 0);
    place(app, "bench", 31, 38, 0);
    place(app, "planter", 32, 41, 0);
    place(app, "jukebox", 30, 41, 0);
    // Restroom: two toilets along the back, a sink.
    place(app, "toilet_stall", 34, 40, 0);
    place(app, "toilet_stall", 35, 40, 0);
    place(app, "sink_unit", 37, 41, 0);
    // Bins along the concourse.
    place(app, "trash_bin", 20, 47, 0);
    place(app, "trash_bin", 32, 47, 0);
}

/// Money a later port has saved up to build with, put in by the script.
pub const PROMENADE_SAVINGS: Money = Money::credits(25_000);
pub const GRAND_SAVINGS: Money = Money::credits(60_000);

/// A small promenade: [`promenade_row`], staffed with a cook, two clerks
/// and three janitors (and a technician from day 1, by the run).
pub fn promenade(app: &mut App) {
    app.world_mut().resource_mut::<Wallet>().balance += PROMENADE_SAVINGS;
    promenade_row(app);
    for role in [
        StaffRole::Janitor,
        StaffRole::Janitor,
        StaffRole::Janitor,
        StaffRole::Cook,
        StaffRole::Clerk,
        StaffRole::Clerk,
    ] {
        hire(app, role);
    }
}

/// The promenade built but with its bays unstaffed: no cook or clerks, so
/// the diner, snack bar and shop never open. Janitors as usual.
pub fn promenade_unstaffed(app: &mut App) {
    app.world_mut().resource_mut::<Wallet>().balance += PROMENADE_SAVINGS;
    promenade_row(app);
    for _ in 0..3 {
        hire(app, StaffRole::Janitor);
    }
}

/// The promenade with its bays staffed but nobody to clean.
pub fn promenade_no_janitor(app: &mut App) {
    app.world_mut().resource_mut::<Wallet>().balance += PROMENADE_SAVINGS;
    promenade_row(app);
    for role in [StaffRole::Cook, StaffRole::Clerk, StaffRole::Clerk] {
        hire(app, role);
    }
}

/// A grand promenade: the promenade's north row, a third pad and a second
/// tank, and a south row across a wider concourse with a big diner (two
/// grills, two counters, four tables), a second snack bar, a bigger shop,
/// a second restroom and a staff room. Staffed with three cooks, five
/// clerks and four janitors (and two technicians from day 1, by the run).
pub fn grand_promenade(app: &mut App) {
    app.world_mut().resource_mut::<Wallet>().balance += GRAND_SAVINGS;
    promenade_row(app);
    place(app, "landing_pad", 40, 72, 0);
    place(app, "fuel_pump", 52, 75, 0);
    place(app, "fuel_tank", 55, 52, 0);
    // The concourse widens south, to a second row of bays facing north.
    command(
        app,
        BuildCommand::PlaceFloor {
            rect: rect(10, 50, 39, 61),
            floor: FloorId(1),
        },
    );
    let restroom = rect(34, 56, 37, 59);
    for wall in bay_walls(
        restroom,
        WallId(1),
        &[],
        Some(Doorway {
            side: Side::North,
            offset: 1,
            width: 1,
        }),
    ) {
        command(app, wall);
    }
    for (kind, bay) in [
        ("diner", rect(12, 56, 20, 61)),
        ("snack_bar", rect(21, 56, 24, 61)),
        ("shop", rect(25, 56, 30, 61)),
        ("staff_room", rect(31, 56, 33, 61)),
        ("restroom", restroom),
    ] {
        designate(app, kind, bay);
    }
    // Big diner: two grills at the back, two counters, four tables. The
    // south row mirrors the north: backs at z 61, fronts facing north.
    place(app, "grill_unit", 12, 61, 2);
    place(app, "grill_unit", 14, 61, 2);
    place(app, "service_counter", 12, 58, 2);
    place(app, "service_counter", 15, 58, 2);
    place(app, "table_set", 17, 60, 0);
    place(app, "table_set", 19, 60, 0);
    place(app, "table_set", 17, 57, 0);
    place(app, "table_set", 19, 57, 0);
    place(app, "sign_food", 16, 61, 0);
    place(app, "trash_bin", 20, 56, 0);
    // Second snack bar.
    place(app, "drink_cabinet", 21, 61, 2);
    place(app, "food_cabinet", 23, 61, 2);
    place(app, "service_counter", 22, 58, 2);
    place(app, "bar_stool", 21, 57, 0);
    place(app, "trash_bin", 24, 57, 0);
    // Bigger shop: three shelves and two racks.
    place(app, "shop_shelf", 25, 61, 2);
    place(app, "shop_shelf", 27, 61, 2);
    place(app, "display_rack", 29, 61, 2);
    place(app, "display_rack", 30, 61, 2);
    place(app, "shop_shelf", 29, 58, 2);
    place(app, "service_counter", 26, 58, 2);
    place(app, "sign_shop", 25, 56, 0);
    // Staff room.
    place(app, "staff_locker", 31, 61, 2);
    place(app, "sofa", 32, 61, 2);
    // Second restroom.
    place(app, "toilet_stall", 34, 59, 2);
    place(app, "toilet_stall", 35, 59, 2);
    place(app, "sink_unit", 37, 58, 2);
    place(app, "trash_bin", 20, 53, 0);
    place(app, "trash_bin", 32, 53, 0);
    for role in [
        StaffRole::Janitor,
        StaffRole::Janitor,
        StaffRole::Janitor,
        StaffRole::Janitor,
        StaffRole::Cook,
        StaffRole::Cook,
        StaffRole::Cook,
        StaffRole::Clerk,
        StaffRole::Clerk,
        StaffRole::Clerk,
        StaffRole::Clerk,
    ] {
        hire(app, role);
    }
    // A clerk on the big diner's front counter, so its cooks only cook.
    if let Some(clerk) = hire(app, StaffRole::Clerk) {
        let diner = room_at(app, 12, 56);
        assign(app, clerk, diner);
    }
}

/// The promenade with its diner's cooking moved into a back kitchen behind
/// it: the grill comes out of the diner for a third table, and a kitchen at
/// x 17..=23, z 34..=37, walled except where it opens onto the diner, holds
/// the grill, a rock oven, a deep fryer, a dishwasher, a prep counter and a
/// cold store. Staffed like the promenade, with a second cook in the
/// kitchen and a clerk on the diner's counter so the cooks only cook.
pub fn back_kitchen(app: &mut App) {
    app.world_mut().resource_mut::<Wallet>().balance += PROMENADE_SAVINGS;
    promenade_row(app);
    command(
        app,
        BuildCommand::RemoveObject {
            tile: TilePos::new(17, 38, 0),
        },
    );
    place(app, "table_set", 17, 38, 0);
    let kitchen = rect(17, 34, 23, 37);
    command(
        app,
        BuildCommand::PlaceFloor {
            rect: kitchen,
            floor: FloorId(1),
        },
    );
    for wall in bay_walls(kitchen, WallId(1), &[Side::South], None) {
        command(app, wall);
    }
    designate(app, "kitchen", kitchen);
    // Cookers along the back wall, the cooks' aisle in front of them, a
    // prep island and the cold store, and an aisle through to the diner.
    place(app, "grill_unit", 17, 34, 0);
    place(app, "rock_oven", 19, 34, 0);
    place(app, "deep_fryer", 21, 34, 0);
    place(app, "dishwasher", 23, 34, 0);
    place(app, "prep_counter", 18, 36, 0);
    place(app, "cold_store", 22, 36, 0);
    for role in [
        StaffRole::Janitor,
        StaffRole::Janitor,
        StaffRole::Janitor,
        StaffRole::Clerk,
        StaffRole::Clerk,
    ] {
        hire(app, role);
    }
    let kitchen = room_at(app, 17, 34);
    for _ in 0..2 {
        if let Some(cook) = hire(app, StaffRole::Cook) {
            assign(app, cook, kitchen);
        }
    }
    if let Some(clerk) = hire(app, StaffRole::Clerk) {
        let diner = room_at(app, 17, 38);
        assign(app, clerk, diner);
    }
}

/// A port: a label, a script that builds it, and when technicians are
/// hired (the day, and how many).
#[derive(Clone, Copy)]
pub struct Port {
    pub label: &'static str,
    pub build: fn(&mut App),
    pub technicians: Option<(u64, usize)>,
}

pub const GAS_STATION: Port = Port {
    label: "gas station",
    build: gas_station,
    technicians: Some((4, 1)),
};
pub const TRUCK_STOP: Port = Port {
    label: "truck stop",
    build: truck_stop,
    technicians: Some((4, 1)),
};
pub const PROMENADE: Port = Port {
    label: "promenade",
    build: promenade,
    technicians: Some((1, 1)),
};
pub const GRAND_PROMENADE: Port = Port {
    label: "grand promenade",
    build: grand_promenade,
    technicians: Some((1, 2)),
};
pub const BACK_KITCHEN: Port = Port {
    label: "back kitchen",
    build: back_kitchen,
    technicians: Some((1, 1)),
};

/// The gas station with nobody to mend it: no technician, ever.
pub const GAS_STATION_NO_TECHNICIAN: Port = Port {
    label: "gas station, no technician",
    build: gas_station,
    technicians: None,
};
/// The truck stop with no janitor (a technician from day 4 as usual).
pub const TRUCK_STOP_NO_JANITOR: Port = Port {
    label: "truck stop, no janitor",
    build: truck_stop_unstaffed,
    technicians: Some((4, 1)),
};
/// The promenade with its bays built and nobody to serve in them.
pub const PROMENADE_UNSTAFFED: Port = Port {
    label: "promenade, unstaffed bays",
    build: promenade_unstaffed,
    technicians: Some((1, 1)),
};
/// The promenade with its bays staffed and nobody to clean.
pub const PROMENADE_NO_JANITOR: Port = Port {
    label: "promenade, no janitors",
    build: promenade_no_janitor,
    technicians: Some((1, 1)),
};

/// The inherited station a new game starts with, as the scenario builds
/// it; [`Port::scenario`] makes it, so the script itself does nothing.
pub fn inherited_station(_: &mut App) {}

/// The station a new game inherits: the scenario sets it up, with the guide.
pub const INHERITED_STATION: Port = Port {
    label: "inherited station",
    build: inherited_station,
    technicians: None,
};

/// Every port the `slots` tool can make, by the name it is asked for.
pub const STANDARD: [(&str, Port); 6] = [
    ("gas-station", GAS_STATION),
    ("truck-stop", TRUCK_STOP),
    ("promenade", PROMENADE),
    ("grand-promenade", GRAND_PROMENADE),
    ("back-kitchen", BACK_KITCHEN),
    ("inherited-station", INHERITED_STATION),
];

impl Port {
    /// The scenario a new game of this port starts from: the inherited
    /// station's for it, the empty lot (no guide) for the scripted ports.
    pub fn scenario(&self) -> StartingScenario {
        if self.label == INHERITED_STATION.label {
            StartingScenario::inherited_station()
        } else {
            StartingScenario::default()
        }
    }

    /// A port by name: `promenade`, `truck stop`, `grand-promenade`...
    pub fn named(name: &str) -> Option<Port> {
        let wanted: String = name
            .trim()
            .to_lowercase()
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { '-' })
            .collect();
        STANDARD
            .iter()
            .find(|(id, port)| *id == wanted || port.label == name.trim().to_lowercase())
            .map(|(_, port)| *port)
    }

    /// A new server with this port built on it, ticks not yet run.
    pub fn build_new(&self, seed: u64) -> App {
        let scenario = self.scenario();
        let mut app = server_with(|app| {
            app.insert_resource(scenario);
            if seed != 0 {
                crate::seed_world(app.world_mut(), seed);
            }
        });
        (self.build)(&mut app);
        app
    }
}

/// Plays a port on for `days` game days from where it is, a frame after
/// every tick, hiring its technicians on their day. `each` is called after
/// every tick.
pub fn play(app: &mut App, port: Port, days: u64, mut each: impl FnMut(&mut App, u64)) {
    let start = app.world().resource::<Ledger>().day;
    let mut hired = port
        .technicians
        .is_none_or(|(day, _)| app.world().resource::<GameClock>().day() > day);
    loop {
        step(app);
        let clock = app.world().resource::<GameClock>().clone();
        each(app, clock.tick);
        if let Some((day, count)) = port.technicians
            && !hired
            && clock.day() >= day
        {
            for _ in 0..count {
                hire(app, StaffRole::Technician);
            }
            hired = true;
        }
        if app.world().resource::<Ledger>().day >= start + days {
            break;
        }
    }
}
