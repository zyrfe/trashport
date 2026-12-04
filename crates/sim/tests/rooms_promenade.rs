//! A promenade, end to end through real commands: a concourse with five
//! open-fronted bays in a row (two shops, a diner, a snack bar, a lounge)
//! and an enclosed restroom behind a doorway, furnished until each works,
//! then each broken in a different way and its checklist read back.
//!
//! Staff are assigned with `SetRoomStaff`, standing in for the staff crate.

use bevy::ecs::message::Messages;
use bevy::prelude::*;
use bevy_replicon::prelude::*;
use sim::SimPlugins;
use sim::grid::Grid;
use sim::rooms::{RoomMap, Rooms};
use sim::protocol::build::{BuildCommand, FloorId, WallId};
use sim::protocol::coords::{Rotation, TilePos, TileRect};
use sim::protocol::economy::{Money, Wallet};
use sim::protocol::feedback::CommandRejected;
use sim::protocol::rooms::{
    Doorway, EntranceKind, RoomCommand, RoomId, RoomNeed, RoomStatus, SetRoomStaff, Side,
    bay_walls,
};

fn server() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, SimPlugins));
    app.finish();
    app.cleanup();
    app.update();
    app.world_mut().resource_mut::<Wallet>().balance = Money::credits(1_000_000);
    app
}

fn command<M: Message>(app: &mut App, message: M) {
    app.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message,
    });
    app.update();
}

fn place(app: &mut App, def: &str, x: i32, z: i32) {
    command(
        app,
        BuildCommand::PlaceObject {
            def: def.into(),
            origin: TilePos::new(x, z, 0),
            rotation: Rotation::default(),
        },
    );
}

fn remove(app: &mut App, x: i32, z: i32) {
    command(
        app,
        BuildCommand::RemoveObject {
            tile: TilePos::new(x, z, 0),
        },
    );
}

fn rect(x0: i32, z0: i32, x1: i32, z1: i32) -> TileRect {
    TileRect::from_corners(TilePos::new(x0, z0, 0), TilePos::new(x1, z1, 0))
}

fn walls(app: &mut App, rect: TileRect, open: &[Side], door: Option<Doorway>) {
    for wall in bay_walls(rect, WallId(1), open, door) {
        command(app, wall);
    }
}

fn status(app: &App, id: RoomId) -> RoomStatus {
    let entity = app.world().resource::<Rooms>().entity(id).expect("room");
    app.world().get::<RoomStatus>(entity).expect("status").clone()
}

fn checklist(app: &App, id: RoomId) -> Vec<String> {
    status(app, id).problems.iter().map(|p| p.message()).collect()
}

fn staff(app: &mut App, room: RoomId, staff: u8) {
    app.world_mut().write_message(SetRoomStaff { room, staff });
    app.update();
}

struct Bay {
    name: &'static str,
    kind: &'static str,
    rect: TileRect,
}

#[test]
fn a_promenade_of_bays_works_and_says_why_when_it_does_not() {
    let mut app = server();

    // The concourse and the floor of every bay: bays on the north side,
    // fronts facing south onto the concourse at z 20..=25.
    command(
        &mut app,
        BuildCommand::PlaceFloor {
            rect: rect(10, 14, 45, 25),
            floor: FloorId(2),
        },
    );
    let bays = [
        Bay {
            name: "Bits & Bobs",
            kind: "shop",
            rect: rect(10, 14, 14, 19),
        },
        Bay {
            name: "Tat Emporium",
            kind: "shop",
            rect: rect(15, 14, 19, 19),
        },
        Bay {
            name: "Greasy Joe's",
            kind: "diner",
            rect: rect(20, 14, 26, 19),
        },
        Bay {
            name: "The Munch Hatch",
            kind: "snack_bar",
            rect: rect(27, 14, 30, 19),
        },
        Bay {
            name: "Comfy Corner",
            kind: "lounge",
            rect: rect(31, 14, 35, 19),
        },
    ];
    let restroom = Bay {
        name: "The Throne Room",
        kind: "restroom",
        rect: rect(37, 16, 40, 19),
    };

    // Block out the bays: walls on three sides, the front left open. Side
    // walls between neighbours are shared; building one twice is refused
    // harmlessly. The restroom is walled all round with a doorway onto the
    // concourse.
    for bay in &bays {
        walls(&mut app, bay.rect, &[Side::South], None);
    }
    let door = Doorway {
        side: Side::South,
        offset: 1,
        width: 1,
    };
    walls(&mut app, restroom.rect, &[], Some(door));
    let doorway = TilePos::new(38, 19, 0).south_edge();
    assert_eq!(app.world().resource::<Grid>().wall(doorway), WallId::DOORWAY);

    // Designate them.
    let mut ids = Vec::new();
    for bay in bays.iter().chain([&restroom]) {
        command(
            &mut app,
            RoomCommand::Designate {
                rect: bay.rect,
                kind: bay.kind.into(),
                name: Some(bay.name.into()),
            },
        );
        let id = app
            .world()
            .resource::<RoomMap>()
            .at(TilePos::new(bay.rect.min_x, bay.rect.min_z, 0))
            .unwrap_or_else(|| panic!("{} was designated", bay.name));
        ids.push(id);
    }
    let [shop_a, shop_b, diner, snacks, lounge, loo] = ids[..] else {
        unreachable!()
    };
    assert_eq!(app.world().resource::<Rooms>().len(), 6);
    for &id in &ids {
        assert!(!status(&app, id).working, "nothing works unfurnished");
    }
    assert!(checklist(&app, diner).contains(&"Missing two tables".to_owned()));

    // Furnish. Shops: a counter near the front, shelves and a rack at the back.
    for x in [10, 15] {
        place(&mut app, "service_counter", x + 1, 17);
        place(&mut app, "shop_shelf", x, 14);
        place(&mut app, "shop_shelf", x + 3, 14);
        place(&mut app, "display_rack", x, 16);
        place(&mut app, "sign_shop", x + 4, 17);
    }
    // Diner: grill at the back, counter, two tables, a plant.
    place(&mut app, "grill_unit", 20, 14);
    place(&mut app, "service_counter", 21, 17);
    place(&mut app, "table_set", 23, 14);
    place(&mut app, "table_set", 23, 17);
    place(&mut app, "planter", 26, 14);
    // Snack bar: cabinets at the back, a counter in front.
    place(&mut app, "drink_cabinet", 27, 14);
    place(&mut app, "food_cabinet", 29, 14);
    place(&mut app, "service_counter", 28, 17);
    // Lounge: a sofa, a bench and a plant.
    place(&mut app, "sofa", 31, 14);
    place(&mut app, "bench", 34, 14);
    place(&mut app, "planter", 35, 17);
    // Restroom: two toilets along the back, a sink.
    place(&mut app, "toilet_stall", 37, 16);
    place(&mut app, "toilet_stall", 38, 16);
    place(&mut app, "sink_unit", 40, 17);

    // Without staff the staffed bays still wait.
    assert_eq!(checklist(&app, shop_a), ["No clerk assigned"]);
    assert_eq!(checklist(&app, diner), ["No cook assigned"]);
    assert!(status(&app, lounge).working);
    assert!(status(&app, loo).working);
    for id in [shop_a, shop_b, diner, snacks] {
        staff(&mut app, id, 1);
    }
    for (bay, &id) in bays.iter().chain([&restroom]).zip(&ids) {
        assert!(
            status(&app, id).working,
            "{} works: {:?}",
            bay.name,
            checklist(&app, id)
        );
    }

    // The promenade, as the next pass will see it.
    let rooms = app.world().resource::<Rooms>();
    assert_eq!(rooms.working_count(RoomNeed::Shopping), 2);
    assert_eq!(rooms.working_count(RoomNeed::Hunger), 2, "diner and snack bar");
    assert_eq!(rooms.working_count(RoomNeed::Toilet), 1);
    assert_eq!(rooms.working_count(RoomNeed::Rest), 1);
    let from = TilePos::new(12, 23, 0);
    assert_eq!(rooms.nearest(RoomNeed::Shopping, from).unwrap().room, shop_a);
    assert_eq!(rooms.nearest(RoomNeed::Hunger, from).unwrap().room, diner);
    assert_eq!(rooms.nearest(RoomNeed::Toilet, from).unwrap().room, loo);
    for &id in &ids[..5] {
        let entrances = rooms.entrances(id);
        assert!(
            entrances.iter().any(|e| e.side == Side::South),
            "each bay opens onto the concourse"
        );
        assert!(
            entrances.iter().all(|e| e.side == Side::South),
            "and only there: {entrances:?}"
        );
    }
    let loo_entrances = rooms.entrances(loo);
    assert_eq!(loo_entrances.len(), 1);
    assert_eq!(loo_entrances[0].kind, EntranceKind::Doorway);
    assert_eq!(loo_entrances[0].outside_tiles().next(), Some(TilePos::new(38, 20, 0)));
    let stats = rooms.stats(loo).unwrap();
    assert_eq!(stats.count("toilet"), 2);
    assert_eq!(stats.capacity(RoomNeed::Toilet), 1, "a restroom serves one patron at a time");
    assert_eq!(rooms.objects_tagged(diner, "table").len(), 2);
    assert!(rooms.stats(shop_a).unwrap().quality.furnishing > 0, "the sign and shelves help");

    // Break each one a different way.
    remove(&mut app, 11, 17); // shop A's counter
    staff(&mut app, shop_b, 0); // shop B's clerk walks out
    remove(&mut app, 23, 17); // one of the diner's tables
    command(
        &mut app,
        BuildCommand::PlaceWalls {
            run: Side::South.run_of(bays[3].rect),
            wall: WallId(1),
        },
    ); // the snack bar is bricked up
    command(
        &mut app,
        RoomCommand::Shrink {
            room: lounge,
            rect: rect(33, 14, 35, 19),
        },
    ); // the lounge is squeezed to a corridor
    command(
        &mut app,
        BuildCommand::RemoveWalls {
            run: Side::North.run_of(restroom.rect),
        },
    ); // the restroom loses its back wall

    assert_eq!(checklist(&app, shop_a), ["Missing a counter"]);
    assert_eq!(checklist(&app, shop_b), ["No clerk assigned"]);
    assert_eq!(checklist(&app, diner), ["1 of 2 tables placed"]);
    assert_eq!(checklist(&app, snacks), ["Has no way in"]);
    let lounge_list = checklist(&app, lounge);
    assert_eq!(
        lounge_list,
        [
            "Too narrow: needs a 3 by 3 space, the widest is 2 by 2",
            "1 of 2 seats placed",
            "Missing a bit of decor",
        ]
    );
    assert_eq!(checklist(&app, loo), ["Needs a wall on the north side"]);
    for &id in &ids {
        assert!(!status(&app, id).working);
    }
    let rooms = app.world().resource::<Rooms>();
    for need in [RoomNeed::Shopping, RoomNeed::Hunger, RoomNeed::Toilet, RoomNeed::Rest] {
        assert!(rooms.nearest(need, from).is_none(), "{need:?}: nothing open");
    }

    // Fix one again: the restroom gets its wall back.
    command(
        &mut app,
        BuildCommand::PlaceWalls {
            run: Side::North.run_of(restroom.rect),
            wall: WallId(1),
        },
    );
    assert!(status(&app, loo).working);
    // Walling up its doorway leaves it shut; a doorway again opens it.
    let door_run = sim::protocol::coords::WallRun {
        start: doorway.start(),
        axis: doorway.axis,
        len: 1,
    };
    command(
        &mut app,
        BuildCommand::PlaceWalls {
            run: door_run,
            wall: WallId(1),
        },
    );
    assert_eq!(checklist(&app, loo), ["Has no way in"]);
    command(
        &mut app,
        BuildCommand::PlaceWalls {
            run: door_run,
            wall: WallId::DOORWAY,
        },
    );
    assert!(status(&app, loo).working);
    // Nothing above was refused except the shared walls built twice.
    let refused: Vec<String> = app
        .world_mut()
        .resource_mut::<Messages<CommandRejected>>()
        .drain()
        .map(|r| r.reason)
        .filter(|r| r != "Already built")
        .collect();
    assert!(refused.is_empty(), "{refused:?}");
}
