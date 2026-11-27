//! Doorways over the real transport: a client builds an enclosed restroom
//! with a doorway through ordinary commands and sees it working; walling the
//! doorway up changes the checklist it sees, and a doorway again puts it
//! right. A late joiner sees the doorway in its grid and knows how to draw
//! it.

use std::net::{Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use sim::SimPlugins;
use sim::grid::Grid;
use sim::nav::NavGrid;
use sim::net::{ListenAddr, LocalPlayer, NetMode, NetPlugin};
use sim::protocol::build::{BuildCommand, FloorId, WallId};
use sim::protocol::coords::{Rotation, TilePos, TileRect, WallRun};
use sim::protocol::defs::GameData;
use sim::protocol::economy::{Money, Wallet};
use sim::protocol::rooms::{
    Doorway, EntranceKind, RoomCommand, RoomEntrances, RoomId, RoomStatus, Side, bay_walls,
};
use sim::protocol::site::Site;
use sim::rooms::{RoomIndex, RoomMap};

fn app(mode: NetMode) -> App {
    let mut app = App::new();
    // A sandbox: every room type is open, so the restroom needs no research.
    app.insert_resource(sim::research::ResearchRules {
        enforce_locks: false,
        exempt_server: true,
    });
    app.add_plugins((MinimalPlugins, SimPlugins.set(NetPlugin { mode })));
    app.finish();
    app.cleanup();
    app
}

fn join(server: &App) -> App {
    let port = server.world().resource::<ListenAddr>().0.port();
    app(NetMode::Join {
        addr: SocketAddr::new(Ipv4Addr::LOCALHOST.into(), port),
    })
}

fn connected(app: &mut App) -> bool {
    app.world().resource::<LocalPlayer>().entity.is_some()
        && app.world().get_resource::<Site>().is_some()
}

/// Updates every app until `done` holds for the last one, or panics.
fn run_until(apps: &mut [&mut App], what: &str, mut done: impl FnMut(&mut App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        for app in apps.iter_mut() {
            app.update();
        }
        if done(apps.last_mut().unwrap()) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The checklist and entrances of a replicated room, as `app` sees them.
fn seen(app: &App, id: RoomId) -> Option<(RoomStatus, RoomEntrances)> {
    let entity = app.world().resource::<RoomIndex>().get(id)?;
    let world = app.world();
    Some((
        world.get::<RoomStatus>(entity)?.clone(),
        world.get::<RoomEntrances>(entity)?.clone(),
    ))
}

fn checklist(app: &App, id: RoomId) -> Vec<String> {
    seen(app, id).map_or_else(Vec::new, |(status, _)| {
        status.problems.iter().map(|p| p.message()).collect()
    })
}

fn one_edge(edge: sim::protocol::coords::Edge) -> WallRun {
    WallRun {
        start: edge.start(),
        axis: edge.axis,
        len: 1,
    }
}

#[test]
fn a_restroom_behind_a_doorway_works_for_a_joined_client() {
    let mut server = app(NetMode::Host { port: 0 });
    server.update();
    server.world_mut().resource_mut::<Wallet>().balance = Money::credits(1_000_000);
    let mut client = join(&server);
    run_until(&mut [&mut server, &mut client], "the client to join", connected);

    // The client floors a 4 x 4 restroom, walls it in with a doorway on the
    // south side, designates it and puts in a toilet and a sink.
    let area = TileRect::from_corners(TilePos::new(60, 60, 0), TilePos::new(63, 63, 0));
    let send = |client: &mut App, command: BuildCommand| {
        client.world_mut().write_message(command);
    };
    send(
        &mut client,
        BuildCommand::PlaceFloor {
            rect: area,
            floor: FloorId(1),
        },
    );
    let door = Doorway {
        side: Side::South,
        offset: 1,
        width: 1,
    };
    for command in bay_walls(area, WallId(1), &[], Some(door)) {
        send(&mut client, command);
    }
    client.world_mut().write_message(RoomCommand::Designate {
        rect: area,
        kind: "restroom".into(),
        name: None,
    });
    for (def, x, z) in [("toilet_stall", 60, 60), ("sink_unit", 63, 60)] {
        send(
            &mut client,
            BuildCommand::PlaceObject {
                def: def.into(),
                origin: TilePos::new(x, z, 0),
                rotation: Rotation::default(),
            },
        );
    }
    let doorway = TilePos::new(61, 63, 0).south_edge();
    run_until(
        &mut [&mut server, &mut client],
        "the restroom to be designated",
        |client| client.world().resource::<RoomMap>().count() == 16,
    );
    let id = server
        .world()
        .resource::<RoomMap>()
        .at(TilePos::new(61, 61, 0))
        .expect("the server designated it");

    // The server walks it through the doorway, and the client sees it work.
    run_until(&mut [&mut server, &mut client], "the restroom to work", |client| {
        seen(client, id).is_some_and(|(status, _)| status.working)
    });
    let (_, entrances) = seen(&client, id).unwrap();
    assert_eq!(entrances.0.len(), 1);
    assert_eq!(entrances.0[0].kind, EntranceKind::Doorway);
    assert_eq!(entrances.0[0].side, Side::South);
    let nav = server.world().resource::<NavGrid>();
    assert!(nav.is_doorway(doorway));
    assert!(nav.can_step(TilePos::new(61, 64, 0), TilePos::new(61, 63, 0)));
    assert!(!nav.can_step(TilePos::new(62, 64, 0), TilePos::new(62, 63, 0)), "the wall beside");
    // The client's grid has the doorway, and its data says how to draw it.
    let wall = client.world().resource::<Grid>().wall(doorway);
    assert_eq!(wall, WallId::DOORWAY);
    let data = client.world().resource::<GameData>();
    assert!(data.wall_passable(wall));
    assert_eq!(
        data.wall(wall).and_then(|def| def.model_path()).as_deref(),
        Some("models/structures/door_frame.glb")
    );

    // Walling the doorway up: the client's checklist says there is no way in.
    send(
        &mut client,
        BuildCommand::PlaceWalls {
            run: one_edge(doorway),
            wall: WallId(1),
        },
    );
    run_until(&mut [&mut server, &mut client], "the checklist to change", |client| {
        checklist(client, id) == ["Has no way in"]
    });
    assert!(!seen(&client, id).unwrap().0.working);
    assert!(!server.world().resource::<NavGrid>().reaches_outdoors(TilePos::new(61, 61, 0)));

    // A doorway again, and a late joiner sees all of it.
    send(
        &mut client,
        BuildCommand::PlaceWalls {
            run: one_edge(doorway),
            wall: WallId::DOORWAY,
        },
    );
    run_until(&mut [&mut server, &mut client], "the restroom to work again", |client| {
        seen(client, id).is_some_and(|(status, _)| status.working)
    });
    let mut late = join(&server);
    run_until(
        &mut [&mut server, &mut client, &mut late],
        "the late joiner to see the restroom",
        |late| {
            connected(late)
                && late.world().resource::<Grid>().wall(doorway) == WallId::DOORWAY
                && seen(late, id).is_some_and(|(status, _)| status.working)
        },
    );
}
