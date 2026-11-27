//! Rooms over the real transport: a server app and client apps in one
//! process, talking UDP on localhost as `cargo run -p game` does. A client
//! designates a room by command; it and a late joiner see the room's tiles,
//! entity, checklist and statistics.

use std::net::{Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use bevy::ecs::message::Messages;
use bevy::prelude::*;
use bevy_replicon::prelude::*;
use sim::SimPlugins;
use sim::net::{ListenAddr, LocalPlayer, NetMode, NetPlugin};
use sim::protocol::build::{BuildCommand, FloorId};
use sim::protocol::coords::{Rotation, TilePos, TileRect};
use sim::protocol::feedback::CommandRejected;
use sim::protocol::rooms::{
    Room, RoomCommand, RoomEntrances, RoomId, RoomProblem, RoomShape, RoomStats, RoomStatus,
    SetRoomStaff,
};
use sim::protocol::site::Site;
use sim::rooms::{RoomIndex, RoomMap, Rooms};

fn app(mode: NetMode) -> App {
    let mut app = App::new();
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

fn server_command<M: Message>(server: &mut App, message: M) {
    server.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message,
    });
}

/// The replicated room with `id` on `app`, with its components.
fn room(
    app: &mut App,
    id: RoomId,
) -> Option<(Room, RoomShape, RoomStatus, RoomEntrances, RoomStats)> {
    let entity = app.world().resource::<RoomIndex>().get(id)?;
    let world = app.world();
    Some((
        world.get::<Room>(entity)?.clone(),
        *world.get::<RoomShape>(entity)?,
        world.get::<RoomStatus>(entity)?.clone(),
        world.get::<RoomEntrances>(entity)?.clone(),
        world.get::<RoomStats>(entity)?.clone(),
    ))
}

/// Every tile the server has in a room matches on the client.
fn same_tiles(server: &App, client: &App) -> bool {
    let (ours, theirs) = (
        server.world().resource::<RoomMap>(),
        client.world().resource::<RoomMap>(),
    );
    ours.count() == theirs.count()
        && ours.chunks().all(|(key, chunk)| {
            theirs
                .chunk(key)
                .is_some_and(|other| other.tiles() == chunk.tiles())
        })
}

#[test]
fn rooms_reach_clients_and_late_joiners() {
    let mut server = app(NetMode::Host { port: 0 });
    server.update();
    let mut client = join(&server);
    run_until(&mut [&mut server, &mut client], "the client to join", connected);

    // The client lays floor and designates a snack bar on it, by command.
    let area = TileRect::from_corners(TilePos::new(40, 40, 0), TilePos::new(43, 42, 0));
    client.world_mut().write_message(BuildCommand::PlaceFloor {
        rect: area,
        floor: FloorId(1),
    });
    client.world_mut().write_message(RoomCommand::Designate {
        rect: area,
        kind: "snack_bar".into(),
        name: None,
    });
    run_until(
        &mut [&mut server, &mut client],
        "the room to replicate",
        |client| client.world().resource::<RoomMap>().count() == 12,
    );
    let id = server
        .world()
        .resource::<RoomMap>()
        .at(TilePos::new(41, 41, 0))
        .expect("the server designated it");
    assert_eq!(client.world().resource::<RoomMap>().at(TilePos::new(43, 42, 0)), Some(id));
    run_until(&mut [&mut server, &mut client], "the room entity", |client| {
        room(client, id).is_some()
    });
    let (identity, shape, status, _, _) = room(&mut client, id).unwrap();
    assert_eq!(identity.kind, "snack_bar");
    assert_eq!(identity.owner, client.world().resource::<LocalPlayer>().id);
    assert_eq!((shape.tiles, shape.bounds), (12, area));
    assert!(!status.working);
    assert!(
        status
            .problems
            .iter()
            .any(|p| matches!(p, RoomProblem::MissingObjects { tag, .. } if tag == "counter")),
        "the client sees the checklist: {:?}",
        status.problems
    );

    // A second designation over it is refused, and the client hears why.
    client.world_mut().write_message(RoomCommand::Designate {
        rect: area,
        kind: "shop".into(),
        name: None,
    });
    let mut refusal = None;
    run_until(&mut [&mut server, &mut client], "the refusal", |client| {
        refusal = refusal.take().or_else(|| {
            client
                .world_mut()
                .resource_mut::<Messages<CommandRejected>>()
                .drain()
                .next()
                .map(|r| r.reason)
        });
        refusal.is_some()
    });
    assert!(refusal.unwrap().starts_with("Overlaps "));

    // The server furnishes and staffs it; the client sees it start working,
    // with its statistics.
    for (def, x) in [("service_counter", 40), ("drink_cabinet", 42), ("bench", 40)] {
        let z = if def == "bench" { 42 } else { 40 };
        server_command(
            &mut server,
            BuildCommand::PlaceObject {
                def: def.into(),
                origin: TilePos::new(x, z, 0),
                rotation: Rotation::default(),
            },
        );
    }
    server.update();
    server.world_mut().write_message(SetRoomStaff { room: id, staff: 1 });
    run_until(&mut [&mut server, &mut client], "the room to work", |client| {
        room(client, id).is_some_and(|(_, _, status, _, _)| status.working)
    });
    let (_, _, status, entrances, stats) = room(&mut client, id).unwrap();
    assert!(status.problems.is_empty());
    assert!(!entrances.0.is_empty());
    assert_eq!(stats.count("counter"), 1);
    assert_eq!(stats.count("seat"), 1);
    assert_eq!(stats.staff, 1);
    let server_stats = server.world().resource::<Rooms>().stats(id).unwrap().clone();
    assert_eq!(stats, server_stats, "the client has the server's statistics");

    // A second room in another chunk, then a late joiner gets everything.
    let far = TileRect::from_corners(TilePos::new(100, 100, 0), TilePos::new(102, 102, 0));
    server_command(
        &mut server,
        BuildCommand::PlaceFloor {
            rect: far,
            floor: FloorId(1),
        },
    );
    server.update();
    server_command(
        &mut server,
        RoomCommand::Designate {
            rect: far,
            kind: "restroom".into(),
            name: None,
        },
    );
    server.update();
    let mut late = join(&server);
    run_until(
        &mut [&mut server, &mut client, &mut late],
        "the late joiner to sync",
        |late| {
            connected(late)
                && late.world().resource::<RoomIndex>().len() == 2
                && late.world().resource::<RoomMap>().count() == 21
        },
    );
    assert!(same_tiles(&server, &late));
    let (identity, _, status, entrances, stats) = room(&mut late, id).unwrap();
    assert_eq!(identity.name, room(&mut server, id).unwrap().0.name);
    assert!(status.working);
    assert_eq!(entrances, room(&mut server, id).unwrap().3);
    assert_eq!(stats, server_stats);
    let far_id = late.world().resource::<RoomMap>().at(TilePos::new(101, 101, 0)).unwrap();
    let (_, _, far_status, _, _) = room(&mut late, far_id).unwrap();
    assert!(
        far_status
            .problems
            .iter()
            .any(|p| matches!(p, RoomProblem::MissingObjects { tag, .. } if tag == "toilet")),
        "{:?}",
        far_status.problems
    );

    // Shrinking and deleting reach both clients; an emptied chunk is dropped.
    client.world_mut().write_message(RoomCommand::Shrink {
        room: id,
        rect: TileRect::from_corners(TilePos::new(43, 40, 0), TilePos::new(43, 42, 0)),
    });
    run_until(
        &mut [&mut server, &mut client, &mut late],
        "the shrink",
        |late| late.world().resource::<RoomMap>().count() == 18,
    );
    client
        .world_mut()
        .write_message(RoomCommand::Delete { room: far_id });
    run_until(
        &mut [&mut server, &mut client, &mut late],
        "the deletion",
        |late| {
            late.world().resource::<RoomIndex>().len() == 1
                && late.world().resource::<RoomMap>().count() == 9
        },
    );
    let server_tiles = server.world().resource::<RoomMap>().count();
    run_until(
        &mut [&mut server, &mut late, &mut client],
        "the first client to catch up",
        |client| {
            client.world().resource::<RoomIndex>().get(far_id).is_none()
                && client.world().resource::<RoomMap>().count() == server_tiles
        },
    );
    assert!(same_tiles(&server, &client));
    assert!(same_tiles(&server, &late));
    assert!(late.world().resource::<RoomMap>().at(TilePos::new(101, 101, 0)).is_none());
}
