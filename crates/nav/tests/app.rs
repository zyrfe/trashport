//! The map follows the world through the real build commands.

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use build::BuildPlugin;
use clock::{ClockPlugin, SimSet};
use grid::GridPlugin;
use nav::{FlowFields, NavBlockers, NavGrid, NavPlugin, STEP_COST};
use net::NetPlugin;
use protocol::build::{BuildCommand, FloorId, PlacedObject, WallId};
use protocol::coords::{Rotation, TilePos, TileRect, Vertex, WallRun};
use protocol::defs::{FloorDef, Footprint, GameData, MapDef, ObjectDef, ObjectLayer, WallDef};

fn object(id: &str, footprint: (u8, u8), blocks: bool, layer: &str) -> ObjectDef {
    // Parsed from RON, so fields added later with defaults need no change here.
    ron::from_str(&format!(
        "(id: {id:?}, name: {id:?}, category: props, footprint: {footprint:?}, \
         blocks_movement: {blocks}, cost: 0, layer: {layer})"
    ))
    .expect("object definition")
}

fn data() -> GameData {
    GameData {
        objects: vec![
            object("cabinet", (1, 1), true, "standard"),
            object("tank", (3, 2), true, "standard"),
            object("pad", (6, 6), false, "ground"),
            ron::from_str(
                "(id: \"stairs\", name: \"Stairs\", category: structures, \
                 footprint: (1, 4), cost: 0, kind: stairs)",
            )
            .expect("stairs definition"),
        ],
        floors: vec![FloorDef {
            id: "concrete".into(),
            name: "Concrete".into(),
            color: (0, 0, 0),
            cost: 0,
        }],
        walls: vec![
            WallDef {
                id: "panel".into(),
                name: "Panel".into(),
                color: (0, 0, 0),
                cost: 0,
                passable: false,
                model: None,
                hatch_panel: None,
            },
            WallDef {
                id: "doorway".into(),
                name: "Doorway".into(),
                color: (0, 0, 0),
                cost: 0,
                passable: true,
                model: Some("door_frame".into()),
                hatch_panel: None,
            },
        ],
        maps: vec![MapDef {
            id: "test".into(),
            name: "Test".into(),
            size: (64, 64),
            levels: 2,
            start_focus: (0.0, 0.0),
        }],
        ..Default::default()
    }
}

/// What a simulation system saw of one tile during the last tick.
#[derive(Resource, Default)]
struct SeenInTick(Option<bool>);

fn app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        NetPlugin::default(),
        ClockPlugin,
        GridPlugin {
            map: Some("test".into()),
        },
        BuildPlugin,
        NavPlugin,
    ))
    .insert_resource(data())
    .init_resource::<SeenInTick>()
    .add_systems(
        FixedUpdate,
        (|nav: Res<NavGrid>, mut seen: ResMut<SeenInTick>| {
            seen.0 = Some(nav.is_walkable(TilePos::new(50, 50, 0)));
        })
        .in_set(SimSet::Main),
    );
    app.finish();
    app.cleanup();
    app.update();
    app
}

fn send(app: &mut App, command: BuildCommand) {
    app.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message: command,
    });
}

fn t(x: i32, z: i32) -> TilePos {
    TilePos::new(x, z, 0)
}

fn nav(app: &App) -> &NavGrid {
    app.world().resource::<NavGrid>()
}

fn cost(app: &App, from: TilePos, to: TilePos) -> Option<u32> {
    let nav = nav(app);
    let path = nav.find_path(from, to)?;
    nav.path_cost(&path)
}

fn field_distance(app: &mut App, goal: TilePos, from: TilePos) -> Option<u32> {
    app.world_mut()
        .resource_scope(|world, mut fields: Mut<FlowFields>| {
            fields.get(world.resource::<NavGrid>(), goal).distance(from)
        })
}

const WALL: WallRun = WallRun {
    start: Vertex::new(10, 0, 0),
    axis: protocol::coords::EdgeAxis::Z,
    len: 30,
};

#[test]
fn routes_follow_build_commands() {
    let mut app = app();
    assert!(nav(&app).is_ready(), "built once the site exists");
    assert_eq!(nav(&app).size(), (64, 64, 2));
    let (from, to) = (t(2, 10), t(20, 10));
    let open = 18 * STEP_COST;
    assert_eq!(cost(&app, from, to), Some(open));
    assert_eq!(field_distance(&mut app, to, from), Some(open));
    let revision = nav(&app).revision();

    // A wall across the way and a tank on the far side.
    send(
        &mut app,
        BuildCommand::PlaceWalls {
            run: WALL,
            wall: WallId(1),
        },
    );
    send(
        &mut app,
        BuildCommand::PlaceObject {
            def: "tank".into(),
            origin: t(14, 9),
            rotation: Rotation::default(),
        },
    );
    app.update();
    let nav_now = nav(&app);
    assert!(nav_now.revision() > revision);
    assert!(!nav_now.is_walkable(t(15, 10)), "under the tank");
    assert!(!nav_now.can_step(t(9, 10), t(10, 10)), "the wall");
    let path = nav_now.find_path(from, to).unwrap();
    assert!(
        path.tiles.iter().any(|tile| tile.z >= 30),
        "goes round the end of the wall"
    );
    assert!(path.tiles.iter().all(|tile| nav_now.is_walkable(*tile)));
    for pair in nav_now.waypoints(&path).windows(2) {
        assert!(nav_now.clear_line(pair[0], pair[1]));
    }
    let detour = nav_now.path_cost(&path).unwrap();
    assert!(detour > open);
    assert_eq!(
        field_distance(&mut app, to, from),
        Some(detour),
        "field recomputed"
    );

    // A landing pad does not get in the way.
    let revision = nav(&app).revision();
    send(
        &mut app,
        BuildCommand::PlaceObject {
            def: "pad".into(),
            origin: t(30, 30),
            rotation: Rotation::default(),
        },
    );
    app.update();
    assert_eq!(nav(&app).revision(), revision, "nothing walkable changed");
    assert!(nav(&app).is_walkable(t(32, 32)));

    // Take them away again and the straight route is back.
    send(&mut app, BuildCommand::RemoveWalls { run: WALL });
    send(&mut app, BuildCommand::RemoveObject { tile: t(15, 10) });
    app.update();
    assert!(nav(&app).revision() > revision);
    assert!(nav(&app).is_walkable(t(15, 10)));
    assert_eq!(cost(&app, from, to), Some(open));
    assert_eq!(field_distance(&mut app, to, from), Some(open));
}

#[test]
fn upper_floors_become_walkable_when_built() {
    let mut app = app();
    let a = TilePos::new(40, 40, 1);
    let b = TilePos::new(46, 44, 1);
    assert!(!nav(&app).is_walkable(a));
    let rect = |level| TileRect::from_corners(a.with_level(level), b.with_level(level));
    send(
        &mut app,
        BuildCommand::PlaceFloor {
            rect: rect(0),
            floor: FloorId(1),
        },
    );
    send(
        &mut app,
        BuildCommand::PlaceFloor {
            rect: rect(1),
            floor: FloorId(1),
        },
    );
    app.update();
    assert!(nav(&app).is_walkable(a));
    assert_eq!(cost(&app, a, b), Some(4 * 14 + 2 * STEP_COST));
    assert!(!nav(&app).reachable(a, t(40, 40)), "no stairs yet");
}

/// Objects placed by simulation code inside a tick are on the map before the
/// next tick's `SimSet::Main`.
#[test]
fn ticks_see_objects_placed_earlier_in_the_frame() {
    let mut app = app();
    app.world_mut().run_schedule(FixedUpdate);
    assert_eq!(app.world().resource::<SeenInTick>().0, Some(true));
    app.world_mut().spawn(PlacedObject {
        def: "cabinet".into(),
        origin: t(50, 50),
        rotation: Rotation::default(),
        size: Footprint::new(1, 1),
        layer: ObjectLayer::Standard,
        owner: None,
    });
    app.world_mut().run_schedule(FixedUpdate);
    assert_eq!(app.world().resource::<SeenInTick>().0, Some(false));
}

/// Blockers set by simulation code are on the map once the frame ends, and
/// a key whose entity is despawned is cleared.
#[test]
fn blockers_follow_their_keys() {
    let mut app = app();
    let ship = app.world_mut().spawn_empty().id();
    let hull = TileRect::from_corners(t(20, 20), t(25, 24));
    let revision = nav(&app).revision();
    app.world_mut()
        .resource_mut::<NavBlockers>()
        .set(ship, hull.tiles().collect());
    app.update();
    assert!(nav(&app).revision() > revision);
    assert!(!nav(&app).is_walkable(t(22, 22)));
    assert!(nav(&app).is_walkable(t(19, 22)));
    let around = cost(&app, t(19, 22), t(26, 22)).unwrap();
    assert!(around > 7 * STEP_COST);

    // Inside a tick, the change is seen by the next tick's main phase.
    app.world_mut()
        .resource_mut::<NavBlockers>()
        .set(ship, vec![t(50, 50)]);
    app.world_mut().run_schedule(FixedUpdate);
    assert_eq!(app.world().resource::<SeenInTick>().0, Some(false));
    assert!(nav(&app).is_walkable(t(22, 22)), "the old set is gone");

    app.world_mut().despawn(ship);
    app.update();
    assert!(app.world().resource::<NavBlockers>().is_empty());
    assert!(nav(&app).is_walkable(t(50, 50)));
}

/// Stairs placed and bulldozed with build commands join and part the levels.
#[test]
fn stairs_built_with_commands_join_levels() {
    let mut app = app();
    for level in 0..2 {
        send(
            &mut app,
            BuildCommand::PlaceFloor {
                rect: TileRect::from_corners(
                    TilePos::new(20, 20, level),
                    TilePos::new(40, 40, level),
                ),
                floor: FloorId(1),
            },
        );
    }
    app.update();
    let (outside, upstairs) = (t(5, 5), TilePos::new(35, 25, 1));
    assert!(!nav(&app).reachable(outside, upstairs));
    let top_field = field_distance(&mut app, upstairs, outside);
    assert_eq!(top_field, None);

    // Facing -X at (25, 30): entry (24, 30, 0), landing (29, 30, 1).
    send(
        &mut app,
        BuildCommand::PlaceObject {
            def: "stairs".into(),
            origin: t(25, 30),
            rotation: Rotation::quarter_turns(3),
        },
    );
    app.update();
    let nav_now = nav(&app);
    let link = nav_now.links().next().expect("the stairs made a link");
    assert_eq!((link.from, link.to), (t(24, 30), TilePos::new(29, 30, 1)));
    assert!(
        !nav_now.is_walkable(TilePos::new(26, 30, 1)),
        "the stairwell is open"
    );
    assert!(nav_now.reachable(outside, upstairs));
    let path = nav_now.find_path(outside, upstairs).unwrap();
    let cost = nav_now.path_cost(&path).unwrap();
    assert!(path.tiles.windows(2).any(|w| w == [link.from, link.to]));
    let points = nav_now.waypoints(&path);
    let i = points.iter().position(|&p| p == link.from).unwrap();
    assert_eq!(points[i + 1], link.to);
    // Flow fields follow it, up and down.
    assert_eq!(field_distance(&mut app, upstairs, outside), Some(cost));
    assert_eq!(field_distance(&mut app, outside, upstairs), Some(cost));

    send(&mut app, BuildCommand::RemoveObject { tile: t(26, 30) });
    app.update();
    assert!(nav(&app).links().next().is_none());
    assert!(!nav(&app).reachable(outside, upstairs));
    assert_eq!(field_distance(&mut app, upstairs, outside), None);
    assert_eq!(field_distance(&mut app, outside, upstairs), None);
}

/// Walls and doorways placed by build commands, and the regions message.
#[test]
fn doorways_built_with_commands_and_the_regions_message() {
    let mut app = app();
    let read = |app: &mut App| -> Vec<nav::RegionsChanged> {
        app.world_mut()
            .resource_mut::<Messages<nav::RegionsChanged>>()
            .drain()
            .collect()
    };
    read(&mut app);
    let walls = |app: &mut App, a: (i32, i32), b: (i32, i32), wall: WallId| {
        send(
            app,
            BuildCommand::PlaceWalls {
                run: WallRun::between(Vertex::new(a.0, a.1, 0), Vertex::new(b.0, b.1, 0)),
                wall,
            },
        );
        app.update();
    };
    const DOOR: WallId = WallId(2);
    // A ring with a doorway in its east side.
    walls(&mut app, (10, 10), (20, 10), WallId(1));
    walls(&mut app, (10, 20), (20, 20), WallId(1));
    walls(&mut app, (10, 10), (10, 20), WallId(1));
    walls(&mut app, (20, 10), (20, 15), WallId(1));
    walls(&mut app, (20, 16), (20, 20), WallId(1));
    walls(&mut app, (20, 15), (20, 16), DOOR);
    assert!(read(&mut app).iter().all(|m| !m.split), "never cut off");
    let (inside, outside) = (t(15, 15), t(30, 15));
    assert!(nav(&app).reaches_outdoors(inside));
    let path = nav(&app).find_path(outside, inside).unwrap();
    assert!(path.tiles.windows(2).any(|p| p == [t(20, 15), t(19, 15)]));
    // Walling the doorway up replaces it in one command, and splits.
    walls(&mut app, (20, 15), (20, 16), WallId(1));
    let messages = read(&mut app);
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].split && !messages[0].joined);
    assert_eq!(messages[0].regions_revision, nav(&app).regions_revision());
    assert!(!nav(&app).reaches_outdoors(inside));
    assert!(nav(&app).find_path(outside, inside).is_none());
    // A doorway again: joined.
    walls(&mut app, (20, 15), (20, 16), DOOR);
    let messages = read(&mut app);
    assert!(messages.len() == 1 && messages[0].joined && !messages[0].split);
    assert_eq!(
        field_distance(&mut app, inside, outside),
        cost(&app, outside, inside)
    );
}
