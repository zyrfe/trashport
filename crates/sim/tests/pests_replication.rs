//! The pest and wear types other crates and the client read arrive on a
//! client: a nest, a cabinet's condition, its breakdown and both reports.
//! An undiscovered nest does not arrive at all until someone sees it.
//! A server and a client in one process over real UDP on localhost, as in
//! `multiplayer.rs`.

use std::net::{Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use sim::SimPlugins;
use sim::build::ObjectIndex;
use sim::net::{ListenAddr, LocalPlayer, NetMode, NetPlugin};
use sim::pests::{Colony, Undiscovered, new_nest};
use sim::protocol::build::BuildCommand;
use sim::protocol::coords::{Rotation, TilePos};
use sim::protocol::defs::GameData;
use sim::protocol::peons::PeonMotion;
use sim::protocol::pests::{Nest, PestReport};
use sim::protocol::site::Site;
use sim::protocol::wear::{Breakdown, Condition, MAX_WEAR, OutOfOrder, WearReport};
use sim::wear::{Upkeep, tuning};

fn app(mode: NetMode) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, SimPlugins.set(NetPlugin { mode })));
    app.finish();
    app.cleanup();
    app
}

/// Updates both apps, running `ticks` simulation ticks on the server each
/// frame, until `done` holds for the client.
fn run_until(
    server: &mut App,
    client: &mut App,
    what: &str,
    ticks: u32,
    mut done: impl FnMut(&mut App) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        for _ in 0..ticks {
            server.world_mut().run_schedule(FixedUpdate);
        }
        server.update();
        client.update();
        if done(client) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn one<C: Component + Clone>(app: &mut App) -> Option<C> {
    let mut query = app.world_mut().query::<&C>();
    query.iter(app.world()).next().cloned()
}

#[test]
fn nests_conditions_and_breakdowns_reach_clients() {
    let mut server = app(NetMode::Host { port: 0 });
    server.update();
    let port = server.world().resource::<ListenAddr>().0.port();
    let mut client = app(NetMode::Join {
        addr: SocketAddr::new(Ipv4Addr::LOCALHOST.into(), port),
    });
    run_until(
        &mut server,
        &mut client,
        "the client to join",
        0,
        |client| {
            client.world().resource::<LocalPlayer>().entity.is_some()
                && client.world().get_resource::<Site>().is_some()
        },
    );

    // A drink cabinet, worn out, and a nest beside it, on the server.
    server.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message: BuildCommand::PlaceObject {
            def: "drink_cabinet".into(),
            origin: TilePos::new(20, 20, 0),
            rotation: Rotation::default(),
        },
    });
    server.update();
    let cabinet = {
        let index = server.world().resource::<ObjectIndex>();
        index.iter().next().map(|(entity, _)| entity).unwrap()
    };
    server.world_mut().get_mut::<Upkeep>(cabinet).unwrap().wear = MAX_WEAR as f32;
    let def = server
        .world()
        .resource::<GameData>()
        .pest("scuttler")
        .unwrap()
        .clone();
    let tile = TilePos::new(21, 19, 0);
    let hidden = server
        .world_mut()
        .spawn((new_nest(&def, tile, 12.0, 0), Replicated))
        .id();

    run_until(
        &mut server,
        &mut client,
        "pests and wear to replicate",
        tuning::UPDATE_TICKS as u32,
        |client| {
            one::<Breakdown>(client).is_some()
                && client
                    .world()
                    .get_resource::<WearReport>()
                    .is_some_and(|r| r.broken == 1)
                && client
                    .world()
                    .get_resource::<PestReport>()
                    .is_some_and(|r| r.nests == 1)
        },
    );
    // Nobody has seen the nest, so it was never sent: the client cannot
    // draw what it does not have.
    for _ in 0..20 {
        server.world_mut().run_schedule(FixedUpdate);
        server.update();
        client.update();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(server.world().get::<Undiscovered>(hidden).is_some());
    assert!(
        one::<Nest>(&mut client).is_none(),
        "an undiscovered nest reached the client"
    );

    // Someone walks past it, and now everyone has it.
    server.world_mut().spawn(PeonMotion {
        pos: tile.center() + Vec3::X,
        ..default()
    });
    run_until(
        &mut server,
        &mut client,
        "the nest to be seen",
        tuning::UPDATE_TICKS as u32,
        |client| one::<Nest>(client).is_some(),
    );
    assert!(server.world().get::<Undiscovered>(hidden).is_none());
    let nest = one::<Nest>(&mut client).unwrap();
    assert_eq!((nest.pest.as_str(), nest.tile), ("scuttler", tile));
    assert!(nest.discovered);
    assert!(nest.population >= 1);
    assert!(one::<OutOfOrder>(&mut client).is_some());
    let condition = one::<Condition>(&mut client).unwrap();
    assert_eq!(condition.wear, MAX_WEAR);
    let reason = one::<Breakdown>(&mut client).unwrap().reason;
    assert!(
        client
            .world()
            .resource::<GameData>()
            .breakdowns
            .reasons("drink_cabinet")
            .contains(&reason)
    );
    // The server's own bookkeeping stays on the server.
    assert!(one::<Colony>(&mut client).is_none());
    assert!(one::<Upkeep>(&mut client).is_none());
}
