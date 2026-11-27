//! A server and a joined client over real UDP on localhost: the client
//! builds a truck stop, watches ships, crew and money replicate, and changes
//! a price.

use std::net::{Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use sim::SimPlugins;
use sim::build::ObjectIndex;
use sim::net::{ListenAddr, LocalPlayer, NetMode, NetPlugin};
use sim::protocol::build::{BuildCommand, PlacedObject};
use sim::protocol::coords::{Rotation, TilePos};
use sim::protocol::economy::{EconomyCommand, Ledger, Money, Stock, Wallet};
use sim::protocol::peons::{Peon, PeonMotion, PeonRole, PeonStatus};
use sim::protocol::ships::Ship;
use sim::protocol::site::Site;

fn app(mode: NetMode) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, SimPlugins.set(NetPlugin { mode })));
    app.finish();
    app.cleanup();
    app
}

/// Updates the server and client until `done` holds for the client, running
/// `ticks` extra simulation ticks on the server each frame so the test does
/// not wait for game time in real time.
fn run_until(
    server: &mut App,
    client: &mut App,
    ticks: u32,
    what: &str,
    mut done: impl FnMut(&mut App, &mut App) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        for _ in 0..ticks {
            server.world_mut().run_schedule(FixedUpdate);
        }
        server.update();
        client.update();
        if done(server, client) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn place(client: &mut App, def: &str, x: i32, z: i32, turns: u8) {
    client.world_mut().write_message(BuildCommand::PlaceObject {
        def: def.into(),
        origin: TilePos::new(x, z, 0),
        rotation: Rotation::quarter_turns(turns),
    });
}

fn first<T: Component + Clone>(app: &mut App) -> Option<(Entity, T)> {
    let mut query = app.world_mut().query::<(Entity, &T)>();
    query.iter(app.world()).next().map(|(e, t)| (e, t.clone()))
}

fn stock_at(app: &mut App, tile: TilePos) -> Option<Stock> {
    let entity = app.world().resource::<ObjectIndex>().top_at(tile)?;
    app.world().get::<Stock>(entity).cloned()
}

#[test]
fn clients_see_trade_and_set_prices() {
    let mut server = app(NetMode::Host { port: 0 });
    server.update();
    let port = server.world().resource::<ListenAddr>().0.port();
    let mut client = app(NetMode::Join {
        addr: SocketAddr::new(Ipv4Addr::LOCALHOST.into(), port),
    });
    run_until(
        &mut server,
        &mut client,
        0,
        "the client to join",
        |_, client| {
            client.world().resource::<LocalPlayer>().entity.is_some()
                && client.world().get_resource::<Site>().is_some()
                && client.world().get_resource::<Wallet>().is_some()
        },
    );
    assert_eq!(
        client.world().resource::<Wallet>().balance,
        sim::economy::tuning::STARTING_BALANCE,
        "the wallet replicates"
    );

    // The client builds; the server charges for it.
    place(&mut client, "landing_pad", 40, 40, 0);
    place(&mut client, "fuel_pump", 52, 43, 0);
    place(&mut client, "fuel_tank", 55, 36, 0);
    place(&mut client, "drink_cabinet", 35, 43, 1);
    place(&mut client, "food_cabinet", 35, 46, 1);
    let drinks = TilePos::new(35, 43, 0);
    run_until(
        &mut server,
        &mut client,
        0,
        "the truck stop",
        |_, client| {
            client.world().resource::<ObjectIndex>().len() == 5
                && stock_at(client, drinks).is_some()
        },
    );
    let stock = stock_at(&mut client, drinks).unwrap();
    assert_eq!(stock.slots.len(), 3, "the cabinet's stock replicates");
    run_until(&mut server, &mut client, 2, "the ledger", |_, client| {
        let ledger = client.world().resource::<Ledger>();
        ledger.all_time.building > Money::ZERO && ledger.all_time.restock > Money::ZERO
    });

    // A ship comes in, with its pad mapped to the client's pad entity.
    run_until(&mut server, &mut client, 10, "a ship", |_, client| {
        first::<Ship>(client).is_some()
    });
    let (_, ship) = first::<Ship>(&mut client).unwrap();
    let pad = client
        .world()
        .get::<PlacedObject>(ship.pad)
        .expect("the pad entity is mapped");
    assert_eq!(pad.def, "landing_pad");
    assert!(!ship.callsign.is_empty());

    // Its crew come ashore and walk about.
    run_until(&mut server, &mut client, 10, "crew ashore", |_, client| {
        first::<Peon>(client).is_some()
    });
    let (peon, crew) = first::<Peon>(&mut client).unwrap();
    let PeonRole::Crew { ship: crew_ship } = crew.role else {
        panic!("the first peon ashore is crew");
    };
    assert!(
        client.world().get::<Ship>(crew_ship).is_some(),
        "crew belong to the ship"
    );
    assert!(client.world().get::<PeonStatus>(peon).is_some());
    let start = client.world().get::<PeonMotion>(peon).copied().unwrap();
    run_until(
        &mut server,
        &mut client,
        2,
        "the crew member to move",
        |_, client| {
            client
                .world()
                .get::<PeonMotion>(peon)
                .is_none_or(|motion| motion.pos.distance(start.pos) > 1.0)
        },
    );
    if let Some(moved) = client.world().get::<PeonMotion>(peon) {
        assert!(moved.pos != start.pos);
    }

    // The client sets a price; the server applies it and it comes back.
    let price = Money::hundredths(299);
    client.world_mut().write_message(EconomyCommand::SetPrice {
        object: drinks,
        slot: 0,
        price,
    });
    run_until(
        &mut server,
        &mut client,
        0,
        "the price change",
        |server, client| {
            stock_at(server, drinks).is_some_and(|s| s.slots[0].price == price)
                && stock_at(client, drinks).is_some_and(|s| s.slots[0].price == price)
        },
    );

    // Landing fees show in the replicated ledger.
    run_until(
        &mut server,
        &mut client,
        10,
        "a landing fee",
        |_, client| client.world().resource::<Ledger>().all_time.landing_fees > Money::ZERO,
    );
    run_until(
        &mut server,
        &mut client,
        0,
        "the wallet to catch up",
        |server, client| {
            client.world().resource::<Wallet>().balance
                == server.world().resource::<Wallet>().balance
        },
    );
}
