//! End to end, headless: rooms and the mess systems on the full simulation.
//! A filthy diner's quality is visibly worse than a clean one's; scuttlers
//! breed in a diner on mess that would not feed them outside, and a nest
//! once seen costs the room; a diner's grill wears and breaks like any
//! machine, and the room counts it out of order.

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use sim::SimPlugins;
use sim::build::ObjectIndex;
use sim::fields::Fields;
use sim::grime::tuning as grime_tuning;
use sim::profile::Tracker;
use sim::protocol::build::{BuildCommand, FloorId};
use sim::protocol::clock::GameClock;
use sim::protocol::coords::{Rotation, TilePos, TileRect};
use sim::protocol::defs::GameData;
use sim::protocol::economy::{Money, Wallet};
use sim::protocol::fields::FieldKind;
use sim::protocol::grime::GRIME_FILTHY;
use sim::protocol::peons::PeonMotion;
use sim::protocol::pests::{Nest, PestArrival};
use sim::protocol::profile::ClassRank;
use sim::protocol::research::{ObjectUnlocks, RoomUnlocks};
use sim::protocol::rooms::{RoomCommand, RoomId, RoomStats};
use sim::protocol::wear::{Breakdown, MAX_WEAR, OutOfOrder};
use sim::rooms::{RoomMap, Rooms};
use sim::wear::Upkeep;

fn server() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, SimPlugins));
    app.finish();
    app.cleanup();
    app.update();
    app.world_mut().resource_mut::<Wallet>().balance += Money::credits(50_000);
    // A Truck Stop already, so diners and grills can be built.
    app.world_mut().resource_mut::<Tracker>().class = ClassRank(1);
    tick(&mut app, 20);
    app.update();
    assert!(app.world().resource::<RoomUnlocks>().is_unlocked("diner"));
    assert!(
        app.world()
            .resource::<ObjectUnlocks>()
            .is_unlocked("grill_unit")
    );
    app
}

fn command<M: Message>(app: &mut App, message: M) {
    app.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message,
    });
}

fn rect(x0: i32, z0: i32, x1: i32, z1: i32) -> TileRect {
    TileRect::from_corners(TilePos::new(x0, z0, 0), TilePos::new(x1, z1, 0))
}

fn place(app: &mut App, def: &str, x: i32, z: i32) -> Entity {
    command(
        app,
        BuildCommand::PlaceObject {
            def: def.into(),
            origin: TilePos::new(x, z, 0),
            rotation: Rotation::default(),
        },
    );
    app.update();
    app.world()
        .resource::<ObjectIndex>()
        .top_at(TilePos::new(x, z, 0))
        .unwrap_or_else(|| panic!("{def} placed"))
}

/// Floors `area` and makes it a room of `kind`.
fn designate(app: &mut App, area: TileRect, kind: &str) -> RoomId {
    command(
        app,
        BuildCommand::PlaceFloor {
            rect: area,
            floor: FloorId(1),
        },
    );
    app.update();
    command(
        app,
        RoomCommand::Designate {
            rect: area,
            kind: kind.into(),
            name: None,
        },
    );
    app.update();
    app.world()
        .resource::<RoomMap>()
        .at(TilePos::new(area.min_x, area.min_z, 0))
        .expect("designated")
}

/// A 6 by 6 diner with a counter, a grill and two tables.
fn diner(app: &mut App, x: i32, z: i32) -> (RoomId, Entity) {
    let room = designate(app, rect(x, z, x + 5, z + 5), "diner");
    place(app, "service_counter", x + 1, z);
    let grill = place(app, "grill_unit", x + 3, z);
    place(app, "table_set", x, z + 3);
    place(app, "table_set", x + 3, z + 3);
    (room, grill)
}

fn tick(app: &mut App, n: u64) {
    for _ in 0..n {
        app.world_mut().run_schedule(FixedUpdate);
    }
}

/// Runs past the next room refresh and lets the rooms crate take it in.
fn refresh(app: &mut App) {
    tick(app, grime_tuning::ROOM_TICKS + 1);
    app.update();
}

fn stats(app: &App, room: RoomId) -> RoomStats {
    let entity = app.world().resource::<Rooms>().entity(room).unwrap();
    app.world().get::<RoomStats>(entity).unwrap().clone()
}

#[test]
fn a_filthy_diner_is_worse_than_a_clean_one() {
    let mut app = server();
    let (clean, _) = diner(&mut app, 10, 10);
    let (filthy, _) = diner(&mut app, 50, 10);
    refresh(&mut app);
    let before = (stats(&app, clean).quality, stats(&app, filthy).quality);
    assert_eq!(before.0, before.1, "alike until one is let go");
    assert_eq!(before.0.cleanliness, grime_tuning::ROOM_CLEAN_BONUS as i16);

    // Filth over half the second diner's floor, and rubbish on it.
    {
        let mut fields = app.world_mut().resource_mut::<Fields>();
        for tile in rect(50, 10, 55, 12).tiles() {
            fields.set(FieldKind::Grime, tile, GRIME_FILTHY + 20);
        }
        fields.set(FieldKind::Litter, TilePos::new(52, 14, 0), 4);
    }
    refresh(&mut app);
    let (clean, filthy) = (stats(&app, clean).quality, stats(&app, filthy).quality);
    eprintln!("quality: clean diner {clean:?}, filthy diner {filthy:?}");
    assert_eq!(clean.cleanliness, grime_tuning::ROOM_CLEAN_BONUS as i16);
    assert!(filthy.cleanliness <= -15, "{filthy:?}");
    assert!(
        clean.total >= filthy.total + 20,
        "visibly worse: {} against {}",
        filthy.total,
        clean.total
    );
    assert_eq!(clean.furnishing, filthy.furnishing, "furnished alike");
}

#[test]
fn scuttlers_breed_in_a_diner_on_mess_too_thin_outside_and_cost_it() {
    let mut app = server();
    {
        // Every chance taken, so the test turns on food alone.
        let mut data = app.world_mut().resource_mut::<GameData>();
        let def = data.pests.iter_mut().find(|d| d.id == "scuttler").unwrap();
        let PestArrival::Breeds {
            chance_per_hour, ..
        } = &mut def.arrival;
        *chance_per_hour = 1.0;
    }
    // A diner and a bare patch of floor alike, each with a walled corner,
    // and the same litter on both.
    let room = designate(&mut app, rect(20, 20, 27, 27), "diner");
    let outside = rect(60, 20, 67, 27);
    command(
        &mut app,
        BuildCommand::PlaceFloor {
            rect: outside,
            floor: FloorId(1),
        },
    );
    app.update();
    {
        use sim::protocol::build::WallId;
        let mut grid = app.world_mut().resource_mut::<sim::grid::Grid>();
        for corner in [TilePos::new(20, 20, 0), TilePos::new(60, 20, 0)] {
            grid.set_wall(corner.north_edge(), WallId(1));
            grid.set_wall(corner.west_edge(), WallId(1));
        }
    }
    app.update();
    {
        let mut fields = app.world_mut().resource_mut::<Fields>();
        for (x, z) in [(22, 22), (62, 22)] {
            for tile in rect(x, z, x + 3, z + 4).tiles() {
                fields.set(FieldKind::Litter, tile, 1);
            }
        }
    }
    let quality_before = {
        refresh(&mut app);
        stats(&app, room).quality.cleanliness
    };

    // A day and a half: a nest in the diner, none outside.
    let mut nests = Vec::new();
    for _ in 0..36 {
        tick(&mut app, 150);
        let mut query = app.world_mut().query::<(Entity, &Nest)>();
        nests = query
            .iter(app.world())
            .map(|(entity, nest)| (entity, nest.clone()))
            .collect();
        if !nests.is_empty() {
            break;
        }
    }
    let hours = app.world().resource::<GameClock>().tick / 150;
    eprintln!("nests after {hours} hours: {nests:?}");
    assert_eq!(nests.len(), 1, "{nests:?}");
    let (entity, nest) = nests.pop().unwrap();
    let map = app.world().resource::<RoomMap>();
    assert_eq!(
        map.at(nest.tile),
        Some(room),
        "in the diner: {:?}",
        nest.tile
    );
    assert!(!outside.contains(nest.tile));

    // Unseen, it costs nothing; seen, the diner is worse for it.
    refresh(&mut app);
    assert_eq!(stats(&app, room).quality.cleanliness, quality_before);
    app.world_mut().spawn(PeonMotion {
        pos: nest.tile.center() + Vec3::X,
        ..default()
    });
    tick(&mut app, sim::pests::tuning::UPDATE_TICKS);
    assert!(app.world().get::<Nest>(entity).unwrap().discovered);
    refresh(&mut app);
    let seen = stats(&app, room).quality.cleanliness;
    eprintln!("diner cleanliness: {quality_before} with litter, {seen} with a nest seen");
    assert!(
        seen as f32 <= quality_before as f32 - grime_tuning::ROOM_NEST_POINTS,
        "{seen} vs {quality_before}"
    );
}

#[test]
fn a_diners_grill_wears_breaks_and_counts_against_the_room() {
    let mut app = server();
    let (room, grill) = diner(&mut app, 10, 10);
    assert!(
        app.world().get::<Upkeep>(grill).is_some(),
        "the grill wears"
    );
    app.world_mut().get_mut::<Upkeep>(grill).unwrap().wear = MAX_WEAR as f32;
    tick(&mut app, sim::wear::tuning::UPDATE_TICKS);
    app.update();
    assert!(app.world().get::<OutOfOrder>(grill).is_some());
    let reason = app.world().get::<Breakdown>(grill).unwrap().reason.clone();
    let data = app.world().resource::<GameData>();
    assert!(data.breakdowns.reasons("grill_unit").contains(&reason));
    eprintln!("the Grill {reason}");
    assert_eq!(stats(&app, room).out_of_order, 1);
}
