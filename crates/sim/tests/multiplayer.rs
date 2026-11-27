//! A server app and client apps in one process, talking over real UDP on
//! localhost, exactly as `cargo run -p game` does.

use std::net::{Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use sim::SimPlugins;
use sim::build::ObjectIndex;
use sim::grid::{Grid, Layer};
use sim::net::{ListenAddr, LocalPlayer, NetMode, NetPlugin};
use sim::protocol::build::{BuildCommand, FloorId, PlacedObject};
use sim::protocol::clock::{GameClock, GameSpeed, SetSpeed};
use sim::protocol::coords::{Rotation, TilePos, TileRect};
use sim::protocol::feedback::CommandRejected;
use sim::protocol::players::Player;
use sim::protocol::site::Site;

fn app(mode: NetMode) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, SimPlugins.set(NetPlugin { mode })));
    app.finish();
    app.cleanup();
    app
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

#[test]
fn client_command_replicates_back_to_clients() {
    let mut server = app(NetMode::Host { port: 0 });
    server.update();
    let mut client = join(&server);
    run_until(
        &mut [&mut server, &mut client],
        "the client to join",
        connected,
    );

    // The client asks for floor; the server validates it and replicates it.
    let rect = TileRect::from_corners(TilePos::new(10, 10, 0), TilePos::new(13, 12, 0));
    client.world_mut().write_message(BuildCommand::PlaceFloor {
        rect,
        floor: FloorId(1),
    });
    run_until(
        &mut [&mut server, &mut client],
        "the floor to replicate",
        |client| client.world().resource::<Grid>().count(Layer::Floor) == 12,
    );
    assert_eq!(
        server.world().resource::<Grid>().count(Layer::Floor),
        12,
        "the server applied it"
    );
    assert_eq!(
        client
            .world()
            .resource::<Grid>()
            .floor(TilePos::new(13, 12, 0)),
        FloorId(1)
    );

    // A second change to the same chunk arrives as a diff.
    client.world_mut().write_message(BuildCommand::RemoveFloor {
        rect: TileRect::single(TilePos::new(10, 10, 0)),
    });
    run_until(
        &mut [&mut server, &mut client],
        "the removal to replicate",
        |client| client.world().resource::<Grid>().count(Layer::Floor) == 11,
    );

    // Objects are replicated entities, indexed on the client too.
    client.world_mut().write_message(BuildCommand::PlaceObject {
        def: "food_cabinet".into(),
        origin: TilePos::new(11, 11, 0),
        rotation: Rotation::default(),
    });
    run_until(
        &mut [&mut server, &mut client],
        "the object to replicate",
        |client| client.world().resource::<ObjectIndex>().len() == 1,
    );
    let index = client.world().resource::<ObjectIndex>();
    let entity = index
        .top_at(TilePos::new(12, 11, 0))
        .expect("2x1 covers both tiles");
    let object = client.world().get::<PlacedObject>(entity).unwrap();
    assert_eq!(object.def, "food_cabinet");
    let owner = client.world().resource::<LocalPlayer>().id;
    assert_eq!(object.owner, owner, "the server records who placed it");

    // Alone, a player may pause.
    client
        .world_mut()
        .write_message(SetSpeed(GameSpeed::Paused));
    run_until(&mut [&mut server, &mut client], "the pause", |client| {
        speed(client) == Some(GameSpeed::Paused)
    });

    // A player who joins later gets the whole state.
    let mut late = join(&server);
    run_until(
        &mut [&mut server, &mut client, &mut late],
        "the late joiner to sync",
        |late| {
            connected(late)
                && late.world().resource::<Grid>().count(Layer::Floor) == 11
                && late.world().resource::<ObjectIndex>().len() == 1
        },
    );
    let mut players = late.world_mut().query::<&Player>();
    let mut ids: Vec<u8> = players.iter(late.world()).map(|p| p.id.0).collect();
    ids.sort();
    assert_eq!(ids, [1, 2], "each player has its own number");
    assert!(late.world().get_resource::<GameClock>().is_some());

    // With company the game cannot stay paused, and runs at the slowest request.
    run_until(
        &mut [&mut server, &mut client, &mut late],
        "the unpause",
        |late| speed(late) == Some(GameSpeed::Normal),
    );
    client
        .world_mut()
        .write_message(SetSpeed(GameSpeed::Fastest));
    late.world_mut().write_message(SetSpeed(GameSpeed::Fast));
    run_until(
        &mut [&mut server, &mut client, &mut late],
        "the slowest speed",
        |late| speed(late) == Some(GameSpeed::Fast),
    );
    late.world_mut().write_message(SetSpeed(GameSpeed::Paused));
    let mut refused = false;
    run_until(
        &mut [&mut server, &mut client, &mut late],
        "the refusal",
        |late| {
            refused |= late
                .world_mut()
                .resource_mut::<bevy::ecs::message::Messages<CommandRejected>>()
                .drain()
                .count()
                > 0;
            refused
        },
    );
    assert_eq!(speed(&mut late), Some(GameSpeed::Fast));
}

fn speed(app: &mut App) -> Option<GameSpeed> {
    app.world()
        .get_resource::<GameClock>()
        .map(|clock| clock.speed)
}
