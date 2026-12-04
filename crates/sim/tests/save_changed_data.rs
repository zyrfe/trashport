//! Loading a save after the data files have changed: the save still loads,
//! whatever names an id that is gone is dropped with a warning, and the
//! port plays on.
//!
//! The save is made by a server whose data has more in it than the files
//! do: a floor in the middle of `floors.ron`, a wall, an object, a good, a
//! room type, a ship class, a species, a pest and a port class of its own.
//! To the server that loads it, with the data as the files have it, those
//! are ids that were removed, and floors and port classes that changed
//! places.
//!
//! ```text
//! cargo test -p sim --test save_changed_data -- --nocapture
//! ```

mod support;

use bevy::prelude::*;
use bevy_replicon::prelude::Replicated;
use sim::grid::Grid;
use sim::protocol::build::{FloorId, PlacedObject, WallId};
use sim::protocol::clock::GameClock;
use sim::protocol::coords::{Edge, EdgeAxis, TilePos};
use sim::protocol::defs::GameData;
use sim::protocol::economy::{Stock, StockDef};
use sim::protocol::jobs::StaffRole;
use sim::protocol::peons::{Peon, PeonRole};
use sim::protocol::pests::Nest;
use sim::protocol::profile::PortProfile;
use sim::protocol::research::{ResearchState, RoomUnlocks};
use sim::protocol::ships::{Ship, ShipPhase, Traffic};
use sim::rooms::Rooms;
use sim::save::{Loaded, PendingLoad, format};
use support::*;

/// Tiles away from the port, painted for the test.
const PAINTED: [i32; 4] = [70, 71, 72, 73];

fn tile(x: i32, z: i32) -> TilePos {
    TilePos::new(x, z, 0)
}

/// Adds to the data what the files do not have, each a copy of something
/// they do: to the loading server, ids that were removed.
fn add_old_content(data: &mut GameData) {
    let mut floor = data.floors[0].clone();
    floor.id = "old_lino".into();
    // In second place, so every floor after it moves down one on load.
    data.floors.insert(1, floor);

    let mut wall = data.walls[0].clone();
    wall.id = "old_fence".into();
    data.walls.push(wall);

    let mut good = data.good("fizz").cloned().unwrap_or_else(|| data.goods[0].clone());
    good.id = "old_fizz".into();
    data.goods.push(good);

    let cabinet = data
        .objects
        .iter()
        .position(|def| def.id == "drink_cabinet")
        .expect("a drink cabinet");
    let mut old_cabinet = data.objects[cabinet].clone();
    old_cabinet.id = "old_cabinet".into();
    data.objects.push(old_cabinet);
    // The cabinet the files still have sold the old good too.
    let capacity = data.objects[cabinet].stocks[0].capacity;
    data.objects[cabinet].stocks.push(StockDef {
        good: "old_fizz".into(),
        capacity,
    });

    let mut room = data.room_type("lounge").expect("a lounge").clone();
    room.id = "old_lounge".into();
    data.rooms.push(room);

    let mut ship = data.ships[0].clone();
    ship.id = "old_tug".into();
    data.ships.push(ship);

    let mut species = data.species[0].clone();
    species.id = "old_species".into();
    data.species.push(species);

    let mut pest = data.pests[0].clone();
    pest.id = "old_bug".into();
    data.pests.push(pest);

    let mut class = data.profile.classes[0].clone();
    class.id = "old_class".into();
    // First, so every class moves down one on load and a new port's is gone.
    data.profile.classes.insert(0, class);
}

/// The promenade on a server with the old content, with something of each
/// old kind in it, played until a ship is down and its people are ashore.
fn old_port() -> App {
    let mut app = server_with(|app| {
        add_old_content(&mut app.world_mut().resource_mut::<GameData>());
    });
    promenade(&mut app);
    hire(&mut app, StaffRole::Technician);
    assert!(
        try_place(&mut app, "old_cabinet", 36, 46, 0),
        "the old cabinet is placed"
    );
    designate(&mut app, "old_lounge", rect(12, 45, 15, 48));
    assert!(
        app.world()
            .resource::<Rooms>()
            .iter()
            .any(|room| room.kind() == "old_lounge"),
        "the old lounge is designated"
    );

    let data = app.world().resource::<GameData>().clone();
    let tiles = data.floor_id("tiles").expect("tiles");
    let old_lino = data.floor_id("old_lino").expect("old lino");
    let old_fence = data.wall_id("old_fence").expect("old fence");
    let mut grid = app.world_mut().resource_mut::<Grid>();
    for x in PAINTED {
        grid.set_floor(tile(x, 70), tiles);
        grid.set_floor(tile(x, 71), old_lino);
        grid.set_wall(Edge::new(x, 70, 0, EdgeAxis::X), old_fence);
        grid.set_wall(Edge::new(x, 72, 0, EdgeAxis::X), WallId(2));
    }

    // Until a ship is down with someone ashore from it.
    let mut ready = false;
    for _ in 0..TICKS * 6 {
        step(&mut app);
        let world = app.world_mut();
        let docked: Vec<Entity> = world
            .query::<(Entity, &Ship)>()
            .iter(world)
            .filter(|(_, ship)| ship.phase == ShipPhase::Docked)
            .map(|(entity, _)| entity)
            .collect();
        let ashore = world.query::<&Peon>().iter(world).any(|peon| match peon.role {
            PeonRole::Crew { ship } | PeonRole::Passenger { ship, .. } => docked.contains(&ship),
            _ => false,
        });
        if ashore {
            ready = true;
            break;
        }
    }
    assert!(ready, "a ship docks and its people come ashore");

    // Something of each old kind that the run may not have brought.
    let world = app.world_mut();
    let now = world.resource::<GameClock>().tick;
    let ship = world
        .query::<(Entity, &Ship)>()
        .iter(world)
        .find(|(_, ship)| ship.phase == ShipPhase::Docked)
        .map(|(entity, _)| entity)
        .expect("a docked ship");
    world.get_mut::<Ship>(ship).unwrap().def = "old_tug".into();
    let staff = world
        .query::<(Entity, &Peon)>()
        .iter(world)
        .find(|(_, peon)| matches!(peon.role, PeonRole::Staff { .. }))
        .map(|(entity, _)| entity)
        .expect("someone on staff");
    world.get_mut::<Peon>(staff).unwrap().species = "old_species".into();
    let old_bug = data.pest("old_bug").expect("the old bug").clone();
    let (nest, colony) = sim::pests::new_nest(&old_bug, tile(26, 44), 6.0, now);
    world.spawn((nest, colony, Replicated));
    let mut lab = world.resource_mut::<sim::research::Lab>();
    lab.completed.push("old_project".into());
    lab.queue.push("old_project".into());
    app
}

const TICKS: u64 = sim::protocol::clock::TICKS_PER_DAY;

fn load(bytes: &[u8]) -> App {
    let file = format::read_file(bytes).expect("the save reads");
    let app = server_with(|app| {
        app.insert_resource(PendingLoad::new(file, "a test save"));
    });
    assert_eq!(
        app.world().get_resource::<sim::save::LoadFailed>(),
        None,
        "the save loads"
    );
    app
}

fn count<C: Component>(app: &mut App, matches: impl Fn(&C) -> bool) -> usize {
    let world = app.world_mut();
    world
        .query::<&C>()
        .iter(world)
        .filter(|component| matches(component))
        .count()
}

#[test]
fn a_saved_gas_station_gets_the_tinker_shed_when_its_class_gate_is_removed() {
    let mut old = server_with(|app| {
        let mut data = app.world_mut().resource_mut::<GameData>();
        let waystation = data.profile.classes.iter_mut()
            .find(|class| class.id == "waystation").unwrap();
        waystation.rewards.unlock_rooms.push("workshop".into());
    });
    assert!(!old.world().resource::<RoomUnlocks>().is_unlocked("workshop"));
    let bytes = sim::save::save_bytes(old.world_mut()).expect("saved");
    let loaded = load(&bytes);
    let rooms = loaded.world().resource::<RoomUnlocks>();
    assert!(rooms.is_unlocked("workshop"));
    assert!(!rooms.is_unlocked("kitchen"));
}

#[test]
fn a_save_made_with_data_since_removed_loads_without_it() {
    let mut old = old_port();
    let old_data = old.world().resource::<GameData>().clone();

    // What the save holds of each old kind, and of what should survive.
    assert!(count::<PlacedObject>(&mut old, |o| o.def == "old_cabinet") == 1);
    assert!(count::<Stock>(&mut old, |s| s.slot("old_fizz").is_some()) >= 1);
    assert!(count::<Ship>(&mut old, |s| s.def == "old_tug") >= 1);
    assert!(count::<Peon>(&mut old, |p| p.species == "old_species") >= 1);
    assert!(count::<Nest>(&mut old, |n| n.pest == "old_bug") >= 1);
    let kept_objects = count::<PlacedObject>(&mut old, |o| o.def != "old_cabinet");
    let kept_rooms = old
        .world()
        .resource::<Rooms>()
        .iter()
        .filter(|room| room.kind() != "old_lounge")
        .count();
    let cabinet_stock: Vec<(String, u32)> = {
        let world = old.world_mut();
        world
            .query::<(&PlacedObject, &Stock)>()
            .iter(world)
            .find(|(object, _)| object.def == "drink_cabinet")
            .map(|(_, stock)| {
                stock
                    .slots
                    .iter()
                    .filter(|slot| slot.good != "old_fizz")
                    .map(|slot| (slot.good.clone(), slot.units))
                    .collect()
            })
            .expect("the drink cabinet")
    };
    let floor_name = |data: &GameData, id: FloorId| data.floor(id).map(|def| def.id.clone());
    let wall_name = |data: &GameData, id: WallId| data.wall(id).map(|def| def.id.clone());
    let area: Vec<TilePos> = (8..80)
        .flat_map(|x| (30..80).map(move |z| tile(x, z)))
        .collect();
    let old_floors: Vec<Option<String>> = area
        .iter()
        .map(|t| floor_name(&old_data, old.world().resource::<Grid>().floor(*t)))
        .collect();
    let edges: Vec<Edge> = area
        .iter()
        .flat_map(|t| [EdgeAxis::X, EdgeAxis::Z].map(|axis| Edge::new(t.x, t.z, 0, axis)))
        .collect();
    let old_walls: Vec<Option<String>> = edges
        .iter()
        .map(|e| wall_name(&old_data, old.world().resource::<Grid>().wall(*e)))
        .collect();

    let bytes = sim::save::save_bytes(old.world_mut()).expect("saved");
    let mut app = load(&bytes);
    let data = app.world().resource::<GameData>().clone();

    let report = app.world().resource::<Loaded>().report.clone();
    eprintln!("data changed:\n  {}", report.data_changed.join("\n  "));
    eprintln!("dropped:\n  {}", report.dropped.join("\n  "));
    for kind in [
        "floors",
        "walls",
        "objects",
        "goods",
        "room types",
        "ships",
        "species",
        "pests",
        "port classes",
    ] {
        assert!(
            report.data_changed.iter().any(|line| line.starts_with(kind)),
            "the load says {kind} changed: {:?}",
            report.data_changed
        );
    }
    for what in [
        "old_lino",
        "old_fence",
        "old_cabinet",
        "old_fizz",
        "old_lounge",
        "old_tug",
        "old_species",
        "old_bug",
        "old_project",
        "old_class",
    ] {
        assert!(
            report.dropped.iter().any(|line| line.contains(what)),
            "the load says what became of {what}: {:?}",
            report.dropped
        );
    }

    // Floors and walls followed their ids; the old ones are concrete and
    // nothing.
    let grid = app.world().resource::<Grid>();
    for (t, was) in area.iter().zip(&old_floors) {
        let expected = match was.as_deref() {
            Some("old_lino") => Some(data.floors[0].id.clone()),
            _ => was.clone(),
        };
        assert_eq!(floor_name(&data, grid.floor(*t)), expected, "floor at {t:?}");
    }
    for (e, was) in edges.iter().zip(&old_walls) {
        let expected = match was.as_deref() {
            Some("old_fence") => None,
            _ => was.clone(),
        };
        assert_eq!(wall_name(&data, grid.wall(*e)), expected, "wall at {e:?}");
    }
    assert_eq!(
        floor_name(&data, grid.floor(tile(PAINTED[0], 70))).as_deref(),
        Some("tiles"),
        "a painted floor that moved place is still itself"
    );

    // Everything of an old kind is gone, and nothing else is.
    assert_eq!(count::<PlacedObject>(&mut app, |o| o.def == "old_cabinet"), 0);
    assert_eq!(count::<PlacedObject>(&mut app, |_| true), kept_objects);
    assert_eq!(count::<Stock>(&mut app, |s| s.slot("old_fizz").is_some()), 0);
    assert_eq!(count::<Ship>(&mut app, |s| s.def == "old_tug"), 0);
    assert_eq!(count::<Peon>(&mut app, |p| p.species == "old_species"), 0);
    assert_eq!(count::<Nest>(&mut app, |n| n.pest == "old_bug"), 0);
    let rooms = app.world().resource::<Rooms>();
    assert!(rooms.iter().all(|room| room.kind() != "old_lounge"));
    assert_eq!(rooms.iter().count(), kept_rooms);
    let now_stock: Vec<(String, u32)> = {
        let world = app.world_mut();
        world
            .query::<(&PlacedObject, &Stock)>()
            .iter(world)
            .find(|(object, _)| object.def == "drink_cabinet")
            .map(|(_, stock)| {
                stock
                    .slots
                    .iter()
                    .map(|slot| (slot.good.clone(), slot.units))
                    .collect()
            })
            .expect("the drink cabinet")
    };
    assert_eq!(now_stock, cabinet_stock, "the rest of the shelf is as it was");
    let class = app.world().resource::<PortProfile>().class;
    assert!(
        class.index() < data.profile.classes.len(),
        "the port has a class the data knows"
    );

    // The port plays on: ships keep landing, nobody is left ashore from a
    // ship that is gone, and the forgotten project stays forgotten.
    let landed = app.world().resource::<Traffic>().landed;
    for _ in 0..TICKS {
        step(&mut app);
    }
    assert!(
        app.world().resource::<Traffic>().landed > landed,
        "ships still land"
    );
    let ships: Vec<Entity> = {
        let world = app.world_mut();
        world.query_filtered::<Entity, With<Ship>>().iter(world).collect()
    };
    assert_eq!(
        count::<Peon>(&mut app, |peon| match peon.role {
            PeonRole::Crew { ship } | PeonRole::Passenger { ship, .. } => !ships.contains(&ship),
            _ => false,
        }),
        0,
        "nobody is ashore from a ship that is gone"
    );
    let research = app.world().resource::<ResearchState>();
    assert!(!research.completed.iter().any(|id| id == "old_project"));
    assert!(!research.queue.iter().any(|id| id == "old_project"));
}

#[test]
fn a_save_made_with_the_same_data_drops_nothing() {
    let mut app = server();
    promenade(&mut app);
    for _ in 0..200 {
        step(&mut app);
    }
    let bytes = sim::save::save_bytes(app.world_mut()).expect("saved");
    let loaded = load(&bytes);
    let report = &loaded.world().resource::<Loaded>().report;
    assert_eq!(report.data_changed, Vec::<String>::new());
    assert_eq!(report.dropped, Vec::<String>::new());
}
