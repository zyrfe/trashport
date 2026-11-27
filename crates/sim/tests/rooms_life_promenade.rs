//! A promenade comes to life, over the real transport: a server and a
//! joined client in one process, talking UDP on localhost.
//!
//! The concourse and its bays (a diner, a snack bar, a shop, a restroom, a
//! lounge and a staff room) are built with real build and room commands,
//! blocked out with `bay_walls`. Clerks and a cook are hired by command and
//! assigned, automatically and by command. A Star Bus is spawned onto a
//! booked pad through the ships crate's own `new_ship` and docks the usual
//! way; only its layover is lengthened, so its passengers have time for
//! the whole promenade. Then every room type must have been used, meals
//! cooked, served and eaten seated, retail sold, toilets and sinks used,
//! everyone back aboard with nothing left reserved, and the client must
//! have seen passengers, a seated one, and the staff assignments.
//!
//! Run with `--nocapture` for the numbers.

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use sim::SimPlugins;
use sim::build::ObjectIndex;
use sim::content::ModelMetas;
use sim::net::{ListenAddr, LocalPlayer, NetMode, NetPlugin};
use sim::peons::life::RoomLife;
use sim::peons::{Brain, Claims, Task};
use sim::protocol::build::{BuildCommand, FloorId, PlacedObject, WallId};
use sim::protocol::coords::{Rotation, TilePos, TileRect};
use sim::protocol::defs::GameData;
use sim::protocol::economy::{GoodKind, Ledger, Money, RoomLedger, Stock, Wallet};
use sim::protocol::jobs::StaffRole;
use sim::protocol::peons::{Occupying, Peon, PeonRole, PeonStatus, StaffCommand, StaffRoster};
use sim::protocol::rooms::{Doorway, Room, RoomCommand, RoomId, Side, bay_walls};
use sim::protocol::ships::Traffic;
use sim::protocol::site::Site;
use sim::rooms::{RoomMap, Rooms};
use sim::ships::{PadBookings, ShipRng, new_ship};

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

fn connected(app: &App) -> bool {
    app.world().resource::<LocalPlayer>().entity.is_some()
        && app.world().get_resource::<Site>().is_some()
}

/// Updates both apps until `done` holds, or panics.
fn settle(
    server: &mut App,
    client: &mut App,
    what: &str,
    mut done: impl FnMut(&mut App, &mut App) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        server.update();
        client.update();
        if done(server, client) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn command<M: Message>(server: &mut App, message: M) {
    server.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message,
    });
    server.update();
}

fn rect(x0: i32, z0: i32, x1: i32, z1: i32) -> TileRect {
    TileRect::from_corners(TilePos::new(x0, z0, 0), TilePos::new(x1, z1, 0))
}

fn place(server: &mut App, def: &str, x: i32, z: i32, turns: u8) -> Entity {
    command(
        server,
        BuildCommand::PlaceObject {
            def: def.into(),
            origin: TilePos::new(x, z, 0),
            rotation: Rotation::quarter_turns(turns),
        },
    );
    server
        .world()
        .resource::<ObjectIndex>()
        .top_at(TilePos::new(x, z, 0))
        .unwrap_or_else(|| panic!("{def} at ({x}, {z})"))
}

/// Floors, walls and designates a bay.
fn bay(
    server: &mut App,
    kind: &str,
    rect: TileRect,
    open: &[Side],
    door: Option<Doorway>,
) -> RoomId {
    command(
        server,
        BuildCommand::PlaceFloor {
            rect,
            floor: FloorId(2),
        },
    );
    for wall in bay_walls(rect, WallId(1), open, door) {
        command(server, wall);
    }
    command(
        server,
        RoomCommand::Designate {
            rect,
            kind: kind.into(),
            name: None,
        },
    );
    server
        .world()
        .resource::<RoomMap>()
        .at(TilePos::new(rect.min_x, rect.min_z, 0))
        .unwrap_or_else(|| panic!("{kind} designated"))
}

fn hire(server: &mut App, role: StaffRole) -> Entity {
    command(server, StaffCommand::Hire { role });
    let mut query = server
        .world_mut()
        .query::<(Entity, &sim::protocol::peons::StaffMember)>();
    query
        .iter(server.world())
        .max_by_key(|(_, member)| member.id)
        .map(|(entity, _)| entity)
        .expect("hired")
}

fn working(server: &App, room: RoomId) -> bool {
    server
        .world()
        .resource::<Rooms>()
        .get(room)
        .is_some_and(|r| r.is_working())
}

fn tick(server: &mut App) {
    server.world_mut().run_schedule(FixedUpdate);
}

#[test]
fn a_promenade_of_rooms_serves_a_bus_load_of_passengers() {
    let mut server = app(NetMode::Host { port: 0 });
    server.update();
    server.world_mut().resource_mut::<Wallet>().balance = Money::credits(1_000_000);
    let mut client = join(&server);
    settle(
        &mut server,
        &mut client,
        "the client to join",
        |_, client| connected(client),
    );

    // The concourse, and the bays along its north side, open to it.
    command(
        &mut server,
        BuildCommand::PlaceFloor {
            rect: rect(8, 20, 62, 27),
            floor: FloorId(1),
        },
    );
    let diner = bay(
        &mut server,
        "diner",
        rect(10, 12, 17, 19),
        &[Side::South],
        None,
    );
    let grill = place(&mut server, "grill_unit", 10, 12, 0);
    let diner_counter = place(&mut server, "service_counter", 11, 16, 0);
    place(&mut server, "table_set", 14, 13, 0);
    place(&mut server, "table_set", 14, 17, 0);
    place(&mut server, "planter", 17, 12, 0);
    place(&mut server, "sign_food", 17, 16, 0);

    let snacks = bay(
        &mut server,
        "snack_bar",
        rect(19, 14, 22, 19),
        &[Side::South],
        None,
    );
    place(&mut server, "drink_cabinet", 19, 14, 0);
    place(&mut server, "food_cabinet", 21, 14, 0);
    place(&mut server, "service_counter", 20, 17, 0);
    place(&mut server, "bar_stool", 22, 17, 0);

    let shop = bay(
        &mut server,
        "shop",
        rect(24, 14, 28, 19),
        &[Side::South],
        None,
    );
    place(&mut server, "shop_shelf", 24, 14, 0);
    place(&mut server, "shop_shelf", 27, 14, 0);
    place(&mut server, "display_rack", 24, 16, 0);
    place(&mut server, "service_counter", 26, 17, 0);
    place(&mut server, "sign_shop", 28, 17, 0);

    let door = Doorway {
        side: Side::South,
        offset: 1,
        width: 1,
    };
    let restroom = bay(
        &mut server,
        "restroom",
        rect(30, 16, 33, 19),
        &[],
        Some(door),
    );
    place(&mut server, "toilet_stall", 30, 16, 0);
    place(&mut server, "toilet_stall", 32, 16, 0);
    place(&mut server, "sink_unit", 33, 18, 3);

    let lounge = bay(
        &mut server,
        "lounge",
        rect(35, 14, 39, 19),
        &[Side::South],
        None,
    );
    place(&mut server, "sofa", 35, 14, 0);
    place(&mut server, "bench", 38, 14, 0);
    place(&mut server, "arcade_cabinet", 39, 17, 3);
    place(&mut server, "jukebox", 35, 17, 1);
    place(&mut server, "planter", 37, 18, 0);

    let staff_room = bay(
        &mut server,
        "staff_room",
        rect(41, 16, 44, 19),
        &[Side::South],
        None,
    );
    place(&mut server, "staff_locker", 41, 16, 0);
    place(&mut server, "sofa", 43, 16, 0);

    // Fill every shelf; deliveries stay on.
    {
        let mut stocks = server.world_mut().query::<&mut Stock>();
        for mut stock in stocks.iter_mut(server.world_mut()) {
            for slot in &mut stock.slots {
                slot.units = slot.capacity;
            }
        }
    }
    for room in [diner, snacks, shop] {
        assert!(!working(&server, room), "{room:?} waits for staff");
    }
    for room in [restroom, lounge, staff_room] {
        assert!(
            working(&server, room),
            "{room:?} works: {:?}",
            server.world().resource::<Rooms>().status(room)
        );
    }

    // Staff: two clerks and a cook are assigned to the rooms that need them,
    // and a third clerk is put on the diner's counter by command.
    // Bins along the concourse, and a janitor to keep it clean.
    for x in [18, 29, 40] {
        place(&mut server, "trash_bin", x, 21, 0);
    }
    hire(&mut server, StaffRole::Janitor);
    let cook = hire(&mut server, StaffRole::Cook);
    let clerks = [
        hire(&mut server, StaffRole::Clerk),
        hire(&mut server, StaffRole::Clerk),
    ];
    let diner_clerk = hire(&mut server, StaffRole::Clerk);
    let id = server
        .world()
        .get::<sim::protocol::peons::StaffMember>(diner_clerk)
        .unwrap()
        .id;
    command(
        &mut server,
        StaffCommand::Assign {
            staff: id,
            room: diner,
        },
    );
    for _ in 0..40 {
        tick(&mut server);
        server.update();
    }
    for room in [diner, snacks, shop] {
        assert!(
            working(&server, room),
            "{room:?} staffed: {:?}",
            server.world().resource::<Rooms>().status(room)
        );
    }
    let assigned = |server: &App, staff: Entity| {
        server
            .world()
            .get::<sim::protocol::peons::StaffMember>(staff)
            .and_then(|m| m.room)
    };
    assert_eq!(assigned(&server, cook), Some(diner));
    assert_eq!(assigned(&server, diner_clerk), Some(diner));
    let mut clerk_rooms: Vec<RoomId> = clerks
        .iter()
        .filter_map(|&c| assigned(&server, c))
        .collect();
    clerk_rooms.sort();
    let mut expected = vec![snacks, shop];
    expected.sort();
    assert_eq!(clerk_rooms, expected);

    // A Star Bus docks on a pad off the concourse.
    let pad = place(&mut server, "landing_pad", 20, 30, 0);
    let ship = {
        let world = server.world_mut();
        let now = world.resource::<sim::protocol::clock::GameClock>().tick;
        let def = world
            .resource::<GameData>()
            .ship("star_bus")
            .expect("a passenger ship class")
            .clone();
        let placed = world.resource::<ObjectIndex>().get(pad).unwrap().clone();
        let metas = world.resource::<ModelMetas>().clone();
        let (mut ship, mut visit) = world.resource_scope(|_, mut rng: Mut<ShipRng>| {
            new_ship(&def, pad, &placed, &metas, now, &mut rng.0, None)
        });
        // Driven directly: a full bus and a long layover.
        ship.passengers_total = 24;
        visit.passengers_aboard = 24;
        visit.layover = 2400;
        let entity = world.spawn((ship, visit, Replicated)).id();
        world.resource_mut::<PadBookings>().0.insert(pad, entity);
        entity
    };

    // Run the visit. The server ticks fast; both apps update every few
    // ticks so the client keeps up.
    let mut seen_passengers = 0usize;
    let mut seen_seated_passenger = false;
    let mut seen_roster_rooms = false;
    let mut max_ashore = 0usize;
    let start = Instant::now();
    let mut ticks = 0u64;
    loop {
        for _ in 0..4 {
            tick(&mut server);
            ticks += 1;
        }
        server.update();
        client.update();
        // What the client sees.
        let mut passengers = client
            .world_mut()
            .query::<(&Peon, Option<&Occupying>, &PeonStatus)>();
        let mut count = 0;
        let mut seated_on = Vec::new();
        for (peon, occupying, _) in passengers.iter(client.world()) {
            if matches!(peon.role, PeonRole::Passenger { .. }) {
                count += 1;
                if let Some(on) = occupying.filter(|o| o.sitting && o.socket.starts_with("seat")) {
                    seated_on.push(on.object);
                }
            }
        }
        // The seat marker names the client's own copy of the object.
        for object in seated_on {
            let placed = client.world().get::<PlacedObject>(object);
            assert!(placed.is_some(), "the client knows the seat {object:?}");
            seen_seated_passenger = true;
        }
        seen_passengers = seen_passengers.max(count);
        max_ashore = max_ashore.max(count);
        if let Some(roster) = client.world().get_resource::<StaffRoster>() {
            let rooms: Vec<Option<RoomId>> = roster.staff.iter().map(|e| e.room).collect();
            if rooms.contains(&Some(diner))
                && rooms.contains(&Some(snacks))
                && rooms.contains(&Some(shop))
            {
                seen_roster_rooms = true;
            }
        }
        if server.world().get_entity(ship).is_err() {
            break;
        }
        assert!(ticks < 6000, "the bus never left");
        assert!(start.elapsed() < Duration::from_secs(240), "too slow");
    }

    // Every room type was used.
    let life = server.world().resource::<RoomLife>();
    let stats = life.stats.clone();
    for kind in ["diner", "snack_bar", "shop", "restroom", "lounge"] {
        assert!(
            stats.kind(kind).served > 0,
            "{kind} served nobody: {stats:#?}"
        );
    }
    assert!(
        stats.meals_cooked > 0 && stats.meals_served > 0 && stats.meals_eaten_seated > 0,
        "{stats:#?}"
    );
    assert!(stats.toilet_uses > 0 && stats.sink_uses > 0, "{stats:#?}");
    let data = server.world().resource::<GameData>().clone();
    let ledger = server.world().resource::<Ledger>().clone();
    let retail: u32 = ledger
        .all_time
        .goods
        .iter()
        .filter(|g| {
            data.good(&g.good)
                .is_some_and(|d| d.kind == GoodKind::Retail)
        })
        .map(|g| g.units_sold)
        .sum();
    assert!(retail > 0, "retail goods were sold");
    // Everyone went back aboard and nothing is left reserved.
    let traffic = server.world().resource::<Traffic>().clone();
    assert_eq!(traffic.passengers_left_behind, 0, "{traffic:?}");
    assert_eq!(traffic.crew_left_behind, 0, "{traffic:?}");
    let mut visitors = server.world_mut().query::<&Peon>();
    assert_eq!(
        visitors
            .iter(server.world())
            .filter(|p| p.role.is_customer())
            .count(),
        0,
        "nobody ashore"
    );
    let claims = server.world().resource::<Claims>();
    // Staff on a break may be sitting in the staff room; nothing else holds
    // a seat.
    for (&(object, seat), &holder) in &claims.seats {
        let task = server.world().get::<Brain>(holder).map(|b| b.task);
        let staff = server
            .world()
            .get::<Peon>(holder)
            .is_some_and(|p| matches!(p.role, PeonRole::Staff { .. }));
        assert!(
            staff && task.and_then(|t| t.seat()) == Some((object, seat)),
            "seat {seat} of {object:?} held by {holder:?} doing {task:?}"
        );
    }
    assert!(claims.uses.is_empty(), "{:?}", claims.uses);
    assert!(claims.queues.is_empty(), "{:?}", claims.queues);
    let posts: Vec<(Entity, Entity)> = claims.posts.iter().map(|(&p, &s)| (p, s)).collect();
    for (post, staff) in posts {
        let task = server.world().get::<Brain>(staff).map(|b| b.task);
        assert!(
            matches!(task, Some(Task::GoPost { post: p, .. } | Task::Serve { post: p, .. }) if p == post),
            "post {post:?} held by {staff:?} doing {task:?}"
        );
    }
    let _ = (grill, diner_counter);
    // The client saw the passengers, someone seated, and the assignments.
    assert!(seen_passengers > 0, "the client saw passengers");
    assert!(seen_seated_passenger, "the client saw a seated passenger");
    assert!(seen_roster_rooms, "the client saw the staff assignments");

    // The numbers.
    let mut takings: BTreeMap<String, Money> = BTreeMap::new();
    let mut ledgers = server.world_mut().query::<(&Room, &RoomLedger)>();
    for (room, ledger) in ledgers.iter(server.world()) {
        takings.insert(
            format!("{} ({})", room.name, room.kind),
            ledger.all_time.revenue,
        );
    }
    eprintln!("promenade: {ticks} ticks, {max_ashore} ashore at most, ship phase gone");
    for (kind, counts) in &stats.by_kind {
        let kind = if kind.is_empty() {
            "(loose objects)"
        } else {
            kind.as_str()
        };
        eprintln!(
            "  {kind:<16} visits {:>3}  served {:>3}",
            counts.visits, counts.served
        );
    }
    eprintln!(
        "  meals ordered {} cooked {} served {} eaten seated {} standing {}; snacks seated {}",
        stats.meals_ordered,
        stats.meals_cooked,
        stats.meals_served,
        stats.meals_eaten_seated,
        stats.meals_eaten_standing,
        stats.snacks_seated
    );
    eprintln!(
        "  browses {} toilets {} sinks {} seats {} plays {}; retail units {retail}",
        stats.browses, stats.toilet_uses, stats.sink_uses, stats.seat_uses, stats.plays
    );
    eprintln!(
        "  boarded {}, average satisfaction {:.1}",
        stats.boarded,
        stats.average_satisfaction().unwrap_or(0.0)
    );
    for (room, money) in &takings {
        eprintln!("  takings {room}: {money}");
    }
    for ((kind, why), count) in &stats.gave_up {
        eprintln!("  gave up at {kind:?}: {why} x{count}");
    }
    for (feeling, count) in sim::peons::needs::Feeling::ALL.iter().zip(stats.felt) {
        if count > 0 {
            eprintln!("  felt {feeling:?} x{count}");
        }
    }
}
