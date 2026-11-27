//! Money end to end, over real UDP on localhost: a client builds a port
//! with a research bench, funds research, designates rooms and watches the
//! books. Throughout, the wallet moves by exactly what the ledger says, on
//! the server and on the client. Reaching Truck Stop pays its grant once
//! and opens a room type that was refused before; a capacity project
//! enlarges a cabinet that was already standing; and a sale inside a
//! designated room shows in that room's own ledger on the client.

use std::net::{Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use bevy::ecs::message::Messages;
use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use sim::SimPlugins;
use sim::build::ObjectIndex;
use sim::economy::{SaleAt, Till};
use sim::net::{ListenAddr, LocalPlayer, NetMode, NetPlugin};
use sim::profile::Tracker;
use sim::protocol::build::{BuildCommand, FloorId};
use sim::protocol::coords::{Rotation, TilePos, TileRect};
use sim::protocol::economy::{Ledger, Money, RoomLedger, Stock, Wallet};
use sim::protocol::feedback::CommandRejected;
use sim::protocol::profile::{ClassRank, ClassReached, PortProfile};
use sim::protocol::research::{Funding, ResearchCommand, ResearchState, RoomUnlocks};
use sim::protocol::rooms::{Room, RoomCommand};
use sim::protocol::ships::Traffic;
use sim::protocol::site::Site;
use sim::research::Lab;

fn app(mode: NetMode) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, SimPlugins.set(NetPlugin { mode })));
    app.finish();
    app.cleanup();
    app
}

const START: Money = sim::economy::tuning::STARTING_BALANCE;

/// The wallet has moved by exactly the all-time ledger's net cash.
fn balanced(app: &App) -> bool {
    let world = app.world();
    let (Some(wallet), Some(ledger)) = (
        world.get_resource::<Wallet>(),
        world.get_resource::<Ledger>(),
    ) else {
        return true;
    };
    wallet.balance - START == ledger.all_time.net_cash()
}

/// Updates server and client until `done` holds, running `ticks` extra
/// simulation ticks on the server each frame, and checks the books balance
/// on both every frame.
fn run_until(
    server: &mut App,
    client: &mut App,
    ticks: u32,
    what: &str,
    mut done: impl FnMut(&mut App, &mut App) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        for _ in 0..ticks {
            server.world_mut().run_schedule(FixedUpdate);
            assert!(balanced(server), "the server's books balance");
        }
        server.update();
        client.update();
        assert!(balanced(server), "the server's books balance");
        assert!(balanced(client), "the client's books balance");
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

fn rect(x0: i32, z0: i32, x1: i32, z1: i32) -> TileRect {
    TileRect::from_corners(TilePos::new(x0, z0, 0), TilePos::new(x1, z1, 0))
}

fn designate(client: &mut App, rect: TileRect, kind: &str) {
    client.world_mut().write_message(RoomCommand::Designate {
        rect,
        kind: kind.into(),
        name: None,
    });
}

fn drain<M: Message + Clone>(app: &mut App) -> Vec<M> {
    app.world_mut()
        .resource_mut::<Messages<M>>()
        .drain()
        .collect()
}

/// The room of type `kind` and its ledger, as `app` sees them.
fn room_books(app: &mut App, kind: &str) -> Option<(Room, RoomLedger)> {
    let mut rooms = app.world_mut().query::<(&Room, &RoomLedger)>();
    rooms
        .iter(app.world())
        .find(|(room, _)| room.kind == kind)
        .map(|(room, books)| (room.clone(), books.clone()))
}

fn stock_at(app: &mut App, tile: TilePos) -> Option<Stock> {
    let entity = app.world().resource::<ObjectIndex>().top_at(tile)?;
    app.world().get::<Stock>(entity).cloned()
}

#[test]
fn money_stays_in_the_books_over_the_network() {
    let mut server = app(NetMode::Host { port: 0 });
    server.update();
    let port = server.world().resource::<ListenAddr>().0.port();
    let mut client = app(NetMode::Join {
        addr: SocketAddr::new(Ipv4Addr::LOCALHOST.into(), port),
    });
    run_until(&mut server, &mut client, 0, "the client to join", |_, c| {
        let w = c.world();
        w.resource::<LocalPlayer>().entity.is_some()
            && w.get_resource::<Site>().is_some()
            && w.get_resource::<Wallet>().is_some()
            && w.get_resource::<Ledger>().is_some()
            && w.get_resource::<ResearchState>().is_some()
            && w.get_resource::<RoomUnlocks>().is_some()
    });
    {
        let unlocks = client.world().resource::<RoomUnlocks>();
        assert!(unlocks.is_unlocked("snack_bar"), "open from the start");
        assert!(!unlocks.is_unlocked("diner"), "a Truck Stop room");
    }

    // A gas station with a cabinet on a floored apron and a tinkering bench.
    let shop = rect(33, 42, 36, 45);
    client.world_mut().write_message(BuildCommand::PlaceFloor {
        rect: shop,
        floor: FloorId(1),
    });
    place(&mut client, "landing_pad", 40, 40, 0);
    place(&mut client, "fuel_pump", 52, 43, 0);
    place(&mut client, "fuel_tank", 55, 36, 0);
    let cabinet = TilePos::new(35, 43, 0);
    place(&mut client, "drink_cabinet", 35, 43, 1);
    place(&mut client, "research_bench", 30, 30, 0);
    run_until(&mut server, &mut client, 1, "the port", |_, c| {
        c.world().resource::<ObjectIndex>().len() == 5 && stock_at(c, cabinet).is_some()
    });
    let capacity = stock_at(&mut client, cabinet).unwrap().slots[0].capacity;
    assert_eq!(capacity, 12);

    // A room type the class has not opened is refused, with the reason.
    designate(&mut client, shop, "diner");
    let mut reasons = Vec::new();
    run_until(&mut server, &mut client, 0, "the refusal", |_, c| {
        reasons.extend(drain::<CommandRejected>(c).into_iter().map(|r| r.reason));
        !reasons.is_empty()
    });
    assert_eq!(reasons, ["Greasy Spoon: Needs port class: Truck Stop"]);

    // A snack bar around the cabinet is open, and charged.
    designate(&mut client, shop, "snack_bar");
    run_until(&mut server, &mut client, 1, "the snack bar", |_, c| {
        room_books(c, "snack_bar").is_some()
    });
    assert_eq!(
        client.world().resource::<Ledger>().all_time.rooms,
        Money::credits(16 * 10)
    );

    // Fund research and pick a project; ships come and go meanwhile.
    for command in [
        ResearchCommand::SetFunding(Funding::High),
        ResearchCommand::SetActive(Some("bulk_buying".into())),
    ] {
        client.world_mut().write_message(command);
    }
    run_until(&mut server, &mut client, 10, "research to be paid for", |_, c| {
        c.world().resource::<Ledger>().all_time.research > Money::ZERO
    });

    // Reach Truck Stop: ships served, a good name, and takings, the
    // takings booked as the economy books them.
    {
        let world = server.world_mut();
        world.resource_mut::<Traffic>().refuelled += 6;
        world.resource_mut::<Tracker>().reputation = 45.0;
        world.resource_scope(|world, mut wallet: Mut<Wallet>| {
            let mut ledger = world.resource_mut::<Ledger>();
            sim::economy::charge_landing_fee(Money::credits(1500), &mut wallet, &mut ledger);
        });
    }
    let mut announced = Vec::new();
    run_until(&mut server, &mut client, 5, "the promotion", |_, c| {
        announced.extend(drain::<ClassReached>(c));
        c.world().resource::<PortProfile>().class == ClassRank(1)
            && !announced.is_empty()
            && c.world().resource::<Ledger>().all_time.grants > Money::ZERO
    });
    assert_eq!(announced[0].name, "Truck Stop");
    let grant = announced[0].grant;
    assert_eq!(grant, Money::credits(1500));
    assert_eq!(client.world().resource::<Ledger>().all_time.grants, grant);
    // Paid once, however long the port stays a Truck Stop.
    let mut frames = 0;
    run_until(&mut server, &mut client, 30, "a while", |_, _| {
        frames += 1;
        frames >= 20
    });
    assert_eq!(server.world().resource::<Ledger>().all_time.grants, grant);

    // The diner that was refused is open now.
    run_until(&mut server, &mut client, 0, "the room tool to open", |_, c| {
        c.world().resource::<RoomUnlocks>().is_unlocked("diner")
    });
    let diner = rect(20, 50, 23, 53);
    client.world_mut().write_message(BuildCommand::PlaceFloor {
        rect: diner,
        floor: FloorId(1),
    });
    designate(&mut client, diner, "diner");
    run_until(&mut server, &mut client, 1, "the diner", |_, c| {
        room_books(c, "diner").is_some()
    });
    assert!(drain::<CommandRejected>(&mut client).is_empty());
    assert_eq!(
        client.world().resource::<Ledger>().all_time.rooms,
        Money::credits(16 * 10 + 16 * 25)
    );

    // A capacity project completes: the cabinet already standing holds more.
    client
        .world_mut()
        .write_message(ResearchCommand::SetActive(Some("shelf_stacking".into())));
    run_until(&mut server, &mut client, 0, "the project to start", |_, c| {
        c.world().resource::<ResearchState>().active.as_deref() == Some("shelf_stacking")
    });
    server.world_mut().resource_mut::<Lab>().points = 100.0;
    run_until(&mut server, &mut client, 1, "bigger shelves", |_, c| {
        c.world()
            .resource::<ResearchState>()
            .is_completed("shelf_stacking")
            && stock_at(c, cabinet).is_some_and(|stock| stock.slots[0].capacity > capacity)
    });
    let stock = stock_at(&mut client, cabinet).unwrap();
    assert!(
        stock.slots.iter().all(|slot| slot.capacity == 17),
        "12 x 1.4, rounded: {:?}",
        stock.slots.iter().map(|s| s.capacity).collect::<Vec<_>>()
    );

    // A sale in the snack bar shows in the snack bar's own ledger.
    run_until(&mut server, &mut client, 10, "stock on the shelf", |s, _| {
        stock_at(s, cabinet).is_some_and(|stock| stock.slots[0].units > 0)
    });
    let before = room_books(&mut client, "snack_bar").unwrap().1.all_time.revenue;
    server
        .world_mut()
        .run_system_once(
            move |index: Res<ObjectIndex>, mut stocks: Query<&mut Stock>, mut till: Till| {
                let object = index.top_at(cabinet).unwrap();
                let mut stock = stocks.get_mut(object).unwrap();
                let sale = till.sell(
                    &mut stock.slots[0],
                    1,
                    SaleAt {
                        buyer: None,
                        object,
                        at: cabinet,
                    },
                );
                assert!(sale.is_some());
            },
        )
        .unwrap();
    run_until(&mut server, &mut client, 1, "the room's takings", |_, c| {
        room_books(c, "snack_bar").is_some_and(|(_, books)| books.all_time.revenue > before)
    });
    let (_, books) = room_books(&mut client, "snack_bar").unwrap();
    assert!(books.today.units_sold >= 1 && books.today.revenue > Money::ZERO);
    assert!(books.all_time.gross_profit() > Money::ZERO);

    // The client caught up, and the books still balance at the end.
    run_until(&mut server, &mut client, 0, "the client to catch up", |s, c| {
        c.world().resource::<Wallet>() == s.world().resource::<Wallet>()
            && c.world().resource::<Ledger>() == s.world().resource::<Ledger>()
    });
    let all = &client.world().resource::<Ledger>().all_time;
    eprintln!(
        "wallet {} = start {} + net cash {} (research {}, grants {}, rooms {}, building {}, \
         restock {}, revenue {}, fees {})",
        client.world().resource::<Wallet>().balance,
        START,
        all.net_cash(),
        all.research,
        all.grants,
        all.rooms,
        all.building,
        all.restock,
        all.revenue(),
        all.landing_fees,
    );
}
