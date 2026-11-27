//! A server and a joined client over real UDP on localhost: the client
//! builds a two-storey building with stairs through ordinary build commands.
//! The server can route from outside to the upper floor, and the client sees
//! the stairs and the stairwell cut out of the upper floor.

use std::net::{Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use sim::SimPlugins;
use sim::build::{BuildContext, BuildRejection, ObjectIndex, StairsRejection};
use sim::grid::{Grid, Layer};
use sim::nav::{LinkKind, NavGrid};
use sim::net::{ListenAddr, LocalPlayer, NetMode, NetPlugin};
use sim::protocol::build::{BuildCommand, FloorId, PlacedObject, StairsLayout, WallId};
use sim::protocol::coords::{Level, Rotation, TilePos, TileRect, Vertex, WallRun};
use sim::protocol::feedback::CommandRejected;
use sim::protocol::site::Site;

fn app(mode: NetMode) -> App {
    let mut app = App::new();
    // Stairs come with a port class; this port is a sandbox with every
    // object unlocked.
    app.insert_resource(sim::research::ResearchRules {
        enforce_locks: false,
        exempt_server: true,
    });
    app.add_plugins((MinimalPlugins, SimPlugins.set(NetPlugin { mode })));
    app.finish();
    app.cleanup();
    app
}

/// Updates both apps until `done` holds, or panics.
fn run_until(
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

fn floor(level: Level) -> BuildCommand {
    BuildCommand::PlaceFloor {
        rect: TileRect::from_corners(TilePos::new(20, 20, level), TilePos::new(29, 29, level)),
        floor: FloorId(1),
    }
}

fn walls(a: (i32, i32), b: (i32, i32), level: Level) -> BuildCommand {
    BuildCommand::PlaceWalls {
        run: WallRun::between(Vertex::new(a.0, a.1, level), Vertex::new(b.0, b.1, level)),
        wall: WallId(1),
    }
}

/// The stairs run up the inside of the west wall: facing +Z at (20, 22),
/// entry (20, 26) on the ground, landing (20, 21) upstairs.
const STAIRS_ORIGIN: TilePos = TilePos::new(20, 22, 0);

fn stairs_layout() -> StairsLayout {
    let rotation = Rotation::default();
    StairsLayout::new(
        STAIRS_ORIGIN,
        sim::protocol::defs::Footprint::new(1, 4).rotated(rotation),
        rotation,
    )
}

#[test]
fn stairs_built_over_the_network_lead_upstairs() {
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
        |_, client| {
            client.world().resource::<LocalPlayer>().entity.is_some()
                && client.world().get_resource::<Site>().is_some()
        },
    );
    assert!(client.world().resource::<Site>().levels >= 2);

    // A 10 x 10 building, two storeys: walls all round on both, a door on
    // the ground floor's south side, then stairs inside the west wall.
    let mut commands = vec![
        floor(0),
        floor(1),
        walls((20, 20), (30, 20), 0),
        walls((20, 20), (20, 30), 0),
        walls((30, 20), (30, 30), 0),
        walls((20, 30), (25, 30), 0),
        walls((26, 30), (30, 30), 0),
    ];
    for (a, b) in [
        ((20, 20), (30, 20)),
        ((20, 30), (30, 30)),
        ((20, 20), (20, 30)),
        ((30, 20), (30, 30)),
    ] {
        commands.push(walls(a, b, 1));
    }
    commands.push(BuildCommand::PlaceObject {
        def: "stairs".into(),
        origin: STAIRS_ORIGIN,
        rotation: Rotation::default(),
    });
    for command in commands {
        client.world_mut().write_message(command);
    }

    let s = stairs_layout();
    run_until(
        &mut server,
        &mut client,
        "the stairs and the cut floor to replicate",
        |_, client| {
            let grid = client.world().resource::<Grid>();
            client.world().resource::<ObjectIndex>().len() == 1
                && grid.count(Layer::Floor) == 200 - 4
                && s.stairwell().all(|tile| !grid.has_floor(tile))
        },
    );
    let rejected: Vec<String> = client
        .world_mut()
        .resource_mut::<Messages<CommandRejected>>()
        .drain()
        .map(|m| m.reason)
        .collect();
    assert!(rejected.is_empty(), "nothing refused: {rejected:?}");

    // The client sees the stairs, with the footprint the art is made for.
    let index = client.world().resource::<ObjectIndex>();
    let entity = index.top_at(s.front).expect("the stairs stand there");
    let object = client.world().get::<PlacedObject>(entity).unwrap().clone();
    assert_eq!(object.def, "stairs");
    assert_eq!(StairsLayout::of(&object), s);
    assert_eq!(
        (s.entry, s.landing),
        (TilePos::new(20, 26, 0), TilePos::new(20, 21, 1))
    );
    let grid = client.world().resource::<Grid>();
    assert!(grid.has_floor(s.landing), "the landing keeps its floor");
    assert!(
        grid.has_floor(TilePos::new(21, 23, 1)),
        "beside the stairwell"
    );
    assert!(
        grid.has_wall(TilePos::new(20, 23, 1).west_edge()),
        "the wall upstairs stays"
    );

    // The client's ghost runs the same rules: no floor back in the stairwell.
    let ctx = BuildContext::from_world(client.world()).unwrap();
    let refill = BuildCommand::PlaceFloor {
        rect: TileRect::single(TilePos::new(20, 23, 1)),
        floor: FloorId(1),
    };
    assert_eq!(
        sim::build::plan(&ctx, &refill, None),
        Err(BuildRejection::Stairs(StairsRejection::Stairwell))
    );

    // The server routes from outside, through the door and up the stairs.
    let nav = server.world().resource::<NavGrid>();
    let (outside, upstairs) = (TilePos::new(10, 40, 0), TilePos::new(27, 27, 1));
    assert!(nav.reachable(outside, upstairs));
    let path = nav.find_path(outside, upstairs).expect("a route upstairs");
    let climb = path
        .tiles
        .windows(2)
        .position(|pair| pair == [s.entry, s.landing])
        .expect("the route climbs the stairs");
    assert!(
        path.tiles[..climb].contains(&TilePos::new(25, 29, 0)),
        "in through the door"
    );
    for pair in path.tiles.windows(2) {
        assert!(nav.can_step(pair[0], pair[1]), "{pair:?}");
    }
    let link = nav.link_step(s.entry, s.landing).unwrap();
    assert_eq!(link.kind, LinkKind::Stairs);
    let on_server = server.world().resource::<ObjectIndex>().top_at(s.front);
    assert_eq!(
        link.stairs_entity(),
        on_server,
        "the link belongs to the stairs"
    );
    assert_eq!((link.start, link.end), (s.start(), s.end()));
    let points = nav.waypoints(&path);
    let i = points.iter().position(|&p| p == s.entry).unwrap();
    assert_eq!(points[i + 1], s.landing);
    // And back down again.
    assert!(nav.find_path(upstairs, outside).is_some());
}
