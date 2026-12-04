//! Unit tests for the rooms crate, on a headless server app with the real
//! content, grid and build plugins.

use bevy::ecs::message::Messages;
use build::ObjectIndex;
use content::ModelMetas;
use grid::Grid;
use protocol::build::{BuildCommand, FloorId, WallId};
use protocol::coords::{Rotation, TilePos, TileRect, Vertex, WallRun};
use protocol::feedback::CommandRejected;
use protocol::model::{ModelMeta, ModelSocket};
use protocol::players::{Player, PlayerId};
use protocol::rooms::{
    Doorway, EntranceKind, Room, RoomChange, RoomChanged, RoomCommand, RoomEntrances, RoomId,
    RoomNeed, RoomProblem, RoomShape, RoomStats, RoomStatus, SetRoomQuality, SetRoomStaff, Side,
    bay_walls, bay_walls_with,
};
use protocol::wear::OutOfOrder;

use super::*;

/// A headless server with content, grid, build and rooms.
struct Port {
    app: App,
    /// Who sends commands.
    client: ClientId,
}

fn rect(x0: i32, z0: i32, x1: i32, z1: i32) -> TileRect {
    TileRect::from_corners(TilePos::new(x0, z0, 0), TilePos::new(x1, z1, 0))
}

impl Port {
    fn new() -> Self {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            content::ContentPlugin::default(),
            net::NetPlugin::default(),
            grid::GridPlugin::default(),
            build::BuildPlugin,
            RoomsPlugin,
            nav::NavPlugin,
        ));
        app.finish();
        app.cleanup();
        app.update();
        Self {
            app,
            client: ClientId::Server,
        }
    }

    fn world(&self) -> &World {
        self.app.world()
    }

    fn send<M: Message>(&mut self, message: M) {
        let client_id = self.client;
        self.app
            .world_mut()
            .write_message(FromClient { client_id, message });
    }

    fn step(&mut self) {
        self.app.update();
    }

    /// Sends a build command and applies it.
    fn build(&mut self, command: BuildCommand) {
        self.send(command);
        self.step();
    }

    fn floor(&mut self, rect: TileRect) {
        self.build(BuildCommand::PlaceFloor {
            rect,
            floor: FloorId(1),
        });
    }

    fn place(&mut self, def: &str, x: i32, z: i32, turns: u8) -> Entity {
        self.build(BuildCommand::PlaceObject {
            def: def.into(),
            origin: TilePos::new(x, z, 0),
            rotation: Rotation::quarter_turns(turns),
        });
        self.world()
            .resource::<ObjectIndex>()
            .top_at(TilePos::new(x, z, 0))
            .unwrap_or_else(|| panic!("{def} was not placed at ({x}, {z})"))
    }

    fn unplace(&mut self, x: i32, z: i32) {
        self.build(BuildCommand::RemoveObject {
            tile: TilePos::new(x, z, 0),
        });
    }

    fn walls(&mut self, run: WallRun) {
        self.build(BuildCommand::PlaceWalls {
            run,
            wall: WallId(1),
        });
    }

    /// Sends a room command and applies it. Returns the refusal, if any.
    fn room(&mut self, command: RoomCommand) -> Option<String> {
        self.drain_rejections();
        self.send(command);
        self.step();
        self.drain_rejections().into_iter().next()
    }

    fn drain_rejections(&mut self) -> Vec<String> {
        self.app
            .world_mut()
            .resource_mut::<Messages<CommandRejected>>()
            .drain()
            .map(|r| r.reason)
            .collect()
    }

    /// Floors `rect` and designates it. Returns the new room.
    fn designate(&mut self, rect: TileRect, kind: &str) -> RoomId {
        self.floor(rect);
        let refusal = self.room(RoomCommand::Designate {
            rect,
            kind: kind.into(),
            name: None,
        });
        assert_eq!(refusal, None, "designating {kind}");
        self.map().at(TilePos::new(rect.min_x, rect.min_z, rect.level)).expect("room")
    }

    fn map(&self) -> &RoomMap {
        self.world().resource::<RoomMap>()
    }

    fn rooms(&self) -> &Rooms {
        self.world().resource::<Rooms>()
    }

    fn record(&self, id: RoomId) -> &RoomRecord {
        self.rooms().get(id).expect("room exists")
    }

    fn problems(&self, id: RoomId) -> Vec<RoomProblem> {
        self.record(id).status().problems.clone()
    }

    fn messages(&self, id: RoomId) -> Vec<String> {
        self.problems(id).iter().map(|p| p.message()).collect()
    }

    fn revision(&self, id: RoomId) -> u64 {
        self.record(id).revision()
    }

    fn staff(&mut self, id: RoomId, staff: u8) {
        self.app
            .world_mut()
            .write_message(SetRoomStaff { room: id, staff });
        self.step();
    }

    fn changes(&mut self) -> Vec<(RoomId, RoomChange)> {
        self.app
            .world_mut()
            .resource_mut::<Messages<RoomChanged>>()
            .drain()
            .map(|c| (c.room, c.change))
            .collect()
    }

    fn component<C: Component + Clone>(&self, id: RoomId) -> C {
        let entity = self.record(id).entity();
        self.world().get::<C>(entity).cloned().expect("component")
    }

    /// Walls all round `rect` except an optional doorway.
    fn enclose(&mut self, rect: TileRect, door: Option<Doorway>) {
        for command in bay_walls(rect, WallId(1), &[], door) {
            self.build(command);
        }
    }
}

fn missing(tag: &str) -> impl Fn(&RoomProblem) -> bool + '_ {
    move |p| matches!(p, RoomProblem::MissingObjects { tag: t, .. } if t == tag)
}

// ---------------------------------------------------------------------------
// Designation

#[test]
fn designating_needs_floor_and_records_the_room() {
    let mut port = Port::new();
    let area = rect(10, 10, 13, 13);
    let refusal = port.room(RoomCommand::Designate {
        rect: area,
        kind: "shop".into(),
        name: None,
    });
    assert_eq!(refusal.as_deref(), Some("Needs floor first: 16 tiles are bare"));
    assert!(port.rooms().is_empty());

    // Half floored is still refused, all or nothing.
    port.floor(rect(10, 10, 13, 11));
    let refusal = port.room(RoomCommand::Designate {
        rect: area,
        kind: "shop".into(),
        name: None,
    });
    assert_eq!(refusal.as_deref(), Some("Needs floor first: 8 tiles are bare"));

    // A player designates it; ownership is recorded.
    let player = port
        .app
        .world_mut()
        .spawn(Player {
            id: PlayerId(3),
            color: [0; 3],
            net_id: 0,
        })
        .id();
    port.client = ClientId::Client(player);
    port.floor(area);
    port.changes();
    assert_eq!(
        port.room(RoomCommand::Designate {
            rect: area,
            kind: "shop".into(),
            name: None,
        }),
        None
    );
    let id = port.map().at(TilePos::new(12, 12, 0)).expect("tile is in the room");
    assert_eq!(port.map().count(), 16);
    let record = port.record(id);
    assert_eq!(record.kind(), "shop");
    assert_eq!(record.owner(), Some(PlayerId(3)));
    assert_eq!(record.tile_count(), 16);
    assert_eq!(record.bounds(), area);
    assert_eq!(record.name(), "Bits & Bobs", "the first of the type's names");
    let room: Room = port.component(id);
    assert_eq!((room.id, room.owner, room.level), (id, Some(PlayerId(3)), 0));
    let shape: RoomShape = port.component(id);
    assert_eq!((shape.tiles, shape.bounds), (16, area));
    assert_eq!(port.world().resource::<RoomIndex>().get(id), Some(record.entity()));
    assert_eq!(port.changes(), [(id, RoomChange::Created)]);

    // The next shop gets the next name; a given name is kept, trimmed.
    let other = port.designate(rect(20, 10, 23, 13), "shop");
    assert_eq!(port.record(other).name(), "The Knick-Knackery");
    port.floor(rect(30, 10, 33, 13));
    port.room(RoomCommand::Designate {
        rect: rect(30, 10, 33, 13),
        kind: "shop".into(),
        name: Some("  Gift Grotto ".into()),
    });
    let named = port.map().at(TilePos::new(30, 10, 0)).unwrap();
    assert_eq!(port.record(named).name(), "Gift Grotto");

    // Unknown types and levels are refused. (Refusals to the server's own
    // client come back as local messages.)
    port.client = ClientId::Server;
    port.floor(rect(40, 10, 42, 12));
    assert_eq!(
        port.room(RoomCommand::Designate {
            rect: rect(40, 10, 42, 12),
            kind: "casino".into(),
            name: None,
        })
        .as_deref(),
        Some("Unknown room type `casino`")
    );
    let high = TileRect::from_corners(TilePos::new(40, 10, 9), TilePos::new(41, 11, 9));
    assert_eq!(
        port.room(RoomCommand::Designate {
            rect: high,
            kind: "shop".into(),
            name: None,
        })
        .as_deref(),
        Some("There is no level 9")
    );
}

#[test]
fn rooms_cannot_overlap() {
    let mut port = Port::new();
    port.designate(rect(10, 10, 13, 13), "diner");
    port.floor(rect(12, 12, 16, 16));
    let refusal = port.room(RoomCommand::Designate {
        rect: rect(12, 12, 16, 16),
        kind: "shop".into(),
        name: None,
    });
    assert_eq!(refusal.as_deref(), Some("Overlaps Greasy Joe's"));
    assert_eq!(port.rooms().len(), 1);
    // Right next to it is fine: rooms may share an edge.
    port.designate(rect(14, 10, 16, 13), "shop");
    assert_eq!(port.rooms().len(), 2);
}

#[test]
fn extending_adds_touching_tiles_only() {
    let mut port = Port::new();
    let id = port.designate(rect(10, 10, 12, 12), "lounge");
    let other = port.designate(rect(20, 10, 22, 12), "lounge");
    let revision = port.revision(id);

    // Overlapping the room itself is fine: those tiles are skipped.
    port.floor(rect(10, 13, 12, 14));
    assert_eq!(
        port.room(RoomCommand::Extend {
            room: id,
            rect: rect(10, 12, 12, 14),
        }),
        None
    );
    assert_eq!(port.record(id).tile_count(), 15);
    assert_eq!(port.record(id).bounds(), rect(10, 10, 12, 14));
    assert!(port.revision(id) > revision, "the extended room is recomputed");

    // Not touching.
    port.floor(rect(15, 10, 16, 12));
    assert_eq!(
        port.room(RoomCommand::Extend {
            room: id,
            rect: rect(15, 10, 16, 12),
        })
        .as_deref(),
        Some("Must touch the room it adds to")
    );
    // Into another room.
    port.floor(rect(13, 10, 19, 10));
    assert_eq!(
        port.room(RoomCommand::Extend {
            room: id,
            rect: rect(13, 10, 20, 10),
        })
        .as_deref(),
        Some("Overlaps Comfy Corner")
    );
    assert_eq!(port.record(other).name(), "Comfy Corner");
    // Bare ground.
    assert_eq!(
        port.room(RoomCommand::Extend {
            room: id,
            rect: rect(13, 11, 13, 13),
        })
        .as_deref(),
        Some("Needs floor first: 3 tiles are bare")
    );
    // Nothing new.
    assert_eq!(
        port.room(RoomCommand::Extend {
            room: id,
            rect: rect(10, 10, 11, 11),
        })
        .as_deref(),
        Some("Nothing to change")
    );
    // Another level.
    let up = TileRect::from_corners(TilePos::new(10, 10, 1), TilePos::new(11, 11, 1));
    assert_eq!(
        port.room(RoomCommand::Extend { room: id, rect: up }).as_deref(),
        Some("A room stays on one level")
    );
    assert_eq!(port.record(id).tile_count(), 15);
}

#[test]
fn shrinking_refuses_to_split_and_deletes_when_empty() {
    let mut port = Port::new();
    let id = port.designate(rect(10, 10, 14, 12), "lounge");
    // A column off the end is fine.
    assert_eq!(
        port.room(RoomCommand::Shrink {
            room: id,
            rect: rect(14, 9, 14, 13),
        }),
        None
    );
    assert_eq!(port.record(id).tile_count(), 12);
    assert_eq!(port.record(id).bounds(), rect(10, 10, 13, 12));
    assert_eq!(port.map().at(TilePos::new(14, 11, 0)), None);
    // A column through the middle would leave two pieces.
    let name = port.record(id).name().to_owned();
    assert_eq!(
        port.room(RoomCommand::Shrink {
            room: id,
            rect: rect(12, 10, 12, 12),
        }),
        Some(format!("That would split {name} in two"))
    );
    assert_eq!(port.record(id).tile_count(), 12);
    // A notch out of the middle of an edge is fine.
    assert_eq!(
        port.room(RoomCommand::Shrink {
            room: id,
            rect: rect(12, 10, 12, 10),
        }),
        None
    );
    // Outside the room.
    assert_eq!(
        port.room(RoomCommand::Shrink {
            room: id,
            rect: rect(30, 30, 31, 31),
        })
        .as_deref(),
        Some("None of that is part of the room")
    );
    // Everything: the room goes.
    let entity = port.record(id).entity();
    port.changes();
    assert_eq!(
        port.room(RoomCommand::Shrink {
            room: id,
            rect: rect(0, 0, 40, 40),
        }),
        None
    );
    assert!(port.rooms().get(id).is_none());
    assert!(port.world().get_entity(entity).is_err(), "its entity is despawned");
    assert_eq!(port.map().count(), 0);
    assert_eq!(port.changes(), [(id, RoomChange::Deleted)]);
    assert_eq!(port.world().resource::<RoomIndex>().get(id), None);
}

#[test]
fn retyping_renaming_and_deleting() {
    let mut port = Port::new();
    let id = port.designate(rect(10, 10, 13, 13), "shop");
    assert!(port.problems(id).iter().any(missing("shelf")));

    assert_eq!(
        port.room(RoomCommand::SetType {
            room: id,
            kind: "shop".into(),
        })
        .as_deref(),
        Some("Nothing to change")
    );
    assert_eq!(
        port.room(RoomCommand::SetType {
            room: id,
            kind: "spa".into(),
        })
        .as_deref(),
        Some("Unknown room type `spa`")
    );
    assert_eq!(
        port.room(RoomCommand::SetType {
            room: id,
            kind: "restroom".into(),
        }),
        None
    );
    assert_eq!(port.record(id).kind(), "restroom");
    assert_eq!(port.component::<Room>(id).kind, "restroom");
    let problems = port.problems(id);
    assert!(problems.iter().any(missing("toilet")), "{problems:?}");
    assert!(!problems.iter().any(missing("shelf")));

    for bad in ["", "   ", "this name is far, far too long to fit on a sign"] {
        assert_eq!(
            port.room(RoomCommand::Rename {
                room: id,
                name: bad.into(),
            })
            .as_deref(),
            Some("A name needs 1 to 32 letters")
        );
    }
    port.changes();
    assert_eq!(
        port.room(RoomCommand::Rename {
            room: id,
            name: " The Loo ".into(),
        }),
        None
    );
    assert_eq!(port.component::<Room>(id).name, "The Loo");
    assert_eq!(port.changes(), [(id, RoomChange::Changed)]);

    assert_eq!(port.room(RoomCommand::Delete { room: id }), None);
    assert!(port.rooms().is_empty());
    assert_eq!(
        port.room(RoomCommand::Delete { room: id }).as_deref(),
        Some("That room is gone")
    );
    // The floor stays.
    assert!(port.world().resource::<Grid>().has_floor(TilePos::new(11, 11, 0)));
}

#[derive(Resource, Default)]
struct Seen(Vec<(RoomAction, String, i64)>);

#[test]
fn the_request_hook_sees_costs_and_can_refuse() {
    let mut port = Port::new();
    port.app.init_resource::<Seen>();
    port.app.add_observer(|mut request: On<RoomRequest>, mut seen: ResMut<Seen>| {
        seen.0
            .push((request.plan.action, request.plan.kind.clone(), request.cost()));
        if request.plan.kind == "diner" {
            request.event_mut().refuse("Diners need a Truck Stop");
        }
    });
    port.app
        .add_observer(|applied: On<RoomApplied>, mut seen: ResMut<Seen>| {
            seen.0.push((applied.plan.action, "applied".into(), applied.cost));
        });
    port.floor(rect(10, 10, 13, 13));
    assert_eq!(
        port.room(RoomCommand::Designate {
            rect: rect(10, 10, 13, 13),
            kind: "diner".into(),
            name: None,
        })
        .as_deref(),
        Some("Diners need a Truck Stop")
    );
    assert!(port.rooms().is_empty());
    let id = port.designate(rect(10, 10, 13, 13), "shop");
    port.floor(rect(14, 10, 14, 13));
    port.room(RoomCommand::Extend {
        room: id,
        rect: rect(14, 10, 14, 13),
    });
    port.room(RoomCommand::SetType {
        room: id,
        kind: "lounge".into(),
    });
    let seen = &port.world().resource::<Seen>().0;
    assert_eq!(
        seen.as_slice(),
        [
            (RoomAction::Create, "diner".into(), 16 * 25),
            (RoomAction::Create, "shop".into(), 16 * 15),
            (RoomAction::Create, "applied".into(), 16 * 15),
            (RoomAction::Extend, "shop".into(), 4 * 15),
            (RoomAction::Extend, "applied".into(), 4 * 15),
            (RoomAction::Retype, "lounge".into(), 20 * 10),
            (RoomAction::Retype, "applied".into(), 20 * 10),
        ]
    );
}

// ---------------------------------------------------------------------------
// Following the world

#[test]
fn bulldozing_floor_shrinks_refuses_or_deletes() {
    let mut port = Port::new();
    let id = port.designate(rect(10, 10, 14, 13), "lounge");
    let name = port.record(id).name().to_owned();
    // An edge row: the room shrinks with it.
    port.build(BuildCommand::RemoveFloor {
        rect: rect(10, 13, 14, 13),
    });
    assert_eq!(port.record(id).tile_count(), 15);
    assert_eq!(port.map().at(TilePos::new(12, 13, 0)), None);
    // A column through the middle would split it: refused, floor stays.
    port.drain_rejections();
    port.build(BuildCommand::RemoveFloor {
        rect: rect(12, 10, 12, 12),
    });
    assert_eq!(
        port.drain_rejections(),
        [format!("That would split {name} in two. Shrink the room first")]
    );
    assert!(port.world().resource::<Grid>().has_floor(TilePos::new(12, 11, 0)));
    assert_eq!(port.record(id).tile_count(), 15);
    // Floor next to the room can go without asking.
    port.floor(rect(20, 20, 21, 21));
    port.build(BuildCommand::RemoveFloor {
        rect: rect(20, 20, 21, 21),
    });
    assert!(port.drain_rejections().is_empty());
    // All of it: the room is deleted.
    port.changes();
    port.build(BuildCommand::RemoveFloor {
        rect: rect(0, 0, 30, 30),
    });
    assert!(port.rooms().get(id).is_none());
    assert_eq!(port.changes(), [(id, RoomChange::Deleted)]);
    assert_eq!(port.map().count(), 0);
}

#[test]
fn floor_changed_outside_build_is_followed() {
    let mut port = Port::new();
    let id = port.designate(rect(10, 10, 16, 12), "lounge");
    // Something other than a build command cuts the room in two, a wide
    // part and a narrow one.
    {
        let mut grid = port.app.world_mut().resource_mut::<Grid>();
        for z in 10..=12 {
            grid.set_floor(TilePos::new(14, z, 0), FloorId::NONE);
        }
    }
    port.step();
    let record = port.record(id);
    assert_eq!(record.tile_count(), 12, "the larger part is kept");
    assert_eq!(record.bounds(), rect(10, 10, 13, 12));
    assert_eq!(port.map().count(), 12);
}

#[test]
fn objects_and_walls_update_only_their_room() {
    let mut port = Port::new();
    let a = port.designate(rect(10, 10, 13, 13), "lounge");
    let b = port.designate(rect(20, 10, 23, 13), "lounge");
    let revisions = |port: &Port| (port.revision(a), port.revision(b));
    let start = revisions(&port);

    // An object in A.
    let sofa = port.place("sofa", 10, 10, 0);
    assert_eq!(revisions(&port), (start.0 + 1, start.1));
    assert_eq!(port.rooms().objects(a), [sofa]);
    assert_eq!(port.rooms().room_of_object(sofa), Some(a));
    assert_eq!(port.record(a).stats().count("seat"), 1);
    // Far from both: neither changes.
    port.place("planter", 40, 40, 0);
    assert_eq!(revisions(&port), (start.0 + 1, start.1));
    // Just outside B, where it changes how B can be entered.
    port.place("planter", 24, 11, 0);
    assert_eq!(revisions(&port), (start.0 + 1, start.1 + 1));
    // Removed from A.
    port.unplace(10, 10);
    assert_eq!(revisions(&port), (start.0 + 2, start.1 + 1));
    assert!(port.rooms().objects(a).is_empty());
    assert_eq!(port.rooms().room_of_object(sofa), None);

    // A wall on A's edge, then taken down.
    let run = protocol::rooms::Side::North.run_of(rect(10, 10, 13, 13));
    port.walls(run);
    assert_eq!(revisions(&port), (start.0 + 3, start.1 + 1));
    port.build(BuildCommand::RemoveWalls { run });
    assert_eq!(revisions(&port), (start.0 + 4, start.1 + 1));
    // A wall away from both.
    port.walls(WallRun::between(Vertex::new(40, 30, 0), Vertex::new(45, 30, 0)));
    assert_eq!(revisions(&port), (start.0 + 4, start.1 + 1));
    // Recomputes happen only for dirty rooms.
    assert_eq!(port.rooms().pending(), 0);
}

#[test]
fn objects_straddling_the_edge_count_for_no_room() {
    let mut port = Port::new();
    let id = port.designate(rect(10, 10, 12, 12), "lounge");
    // A 2x1 sofa with one tile inside and one outside.
    port.place("sofa", 12, 11, 0);
    let stats = port.record(id).stats().clone();
    assert_eq!((stats.objects, stats.straddling), (0, 1));
    assert!(port.rooms().objects(id).is_empty());
}

// ---------------------------------------------------------------------------
// Status for every room type

/// Places the required objects of `kind` in a room whose minimum corner is
/// `(x, z)`, along its north row, and assigns staff if it needs any.
fn furnish(port: &mut Port, id: RoomId, kind: &str, x: i32, z: i32) {
    match kind {
        "shop" => {
            port.place("service_counter", x, z, 0);
            port.place("shop_shelf", x + 2, z, 0);
            port.place("display_rack", x, z + 2, 0);
        }
        "diner" => {
            port.place("service_counter", x, z, 0);
            port.place("grill_unit", x + 3, z, 0);
            port.place("table_set", x, z + 2, 0);
            port.place("table_set", x + 3, z + 2, 0);
        }
        "snack_bar" => {
            port.place("service_counter", x, z, 0);
            port.place("drink_cabinet", x + 2, z, 0);
        }
        "restroom" => {
            port.place("toilet_stall", x, z, 0);
            port.place("sink_unit", x + 2, z, 0);
        }
        "staff_room" => {
            port.place("staff_locker", x, z, 0);
            port.place("bench", x + 1, z, 0);
        }
        "lounge" => {
            port.place("sofa", x, z, 0);
            port.place("bench", x + 2, z, 0);
            port.place("planter", x, z + 2, 0);
        }
        "workshop" => {
            port.place("research_bench", x, z, 0);
        }
        "kitchen" => {
            port.place("deep_fryer", x, z, 0);
            port.place("prep_counter", x + 1, z, 0);
        }
        other => panic!("no furnishing for {other}"),
    }
    let needs_staff = port
        .world()
        .resource::<GameData>()
        .room_type(kind)
        .and_then(|def| def.staff.clone());
    if let Some(staff) = needs_staff {
        port.staff(id, staff.count);
    }
}

/// A rectangle big enough for each type.
fn size_for(kind: &str) -> (i32, i32) {
    match kind {
        "diner" => (5, 5),
        "shop" | "lounge" => (4, 4),
        "kitchen" => (4, 3),
        _ => (3, 3),
    }
}

const TYPES: [&str; 8] = [
    "shop",
    "diner",
    "snack_bar",
    "restroom",
    "staff_room",
    "lounge",
    "workshop",
    "kitchen",
];

#[test]
fn every_type_says_what_it_is_missing_and_recovers() {
    let mut port = Port::new();
    let data = port.world().resource::<GameData>().clone();
    for (i, kind) in TYPES.into_iter().enumerate() {
        let (w, d) = size_for(kind);
        let x = 10 + i as i32 * 10;
        let z = 10;
        let area = rect(x, z, x + w - 1, z + d - 1);
        let id = port.designate(area, kind);
        let def = data.room_type(kind).unwrap();
        let problems = port.problems(id);
        for need in &def.required {
            assert!(
                problems.iter().any(missing(&need.tag)),
                "{kind} should miss {}: {problems:?}",
                need.tag
            );
        }
        assert_eq!(
            problems
                .iter()
                .any(|p| matches!(p, RoomProblem::NoStaff { .. })),
            def.staff.is_some(),
            "{kind}: {problems:?}"
        );
        assert!(!port.record(id).is_working());
        if kind == "restroom" {
            port.enclose(
                area,
                Some(Doorway {
                    side: Side::South,
                    offset: 1,
                    width: 1,
                }),
            );
        }
        port.changes();
        furnish(&mut port, id, kind, x, z);
        assert_eq!(port.problems(id), [], "{kind} is furnished");
        assert!(port.record(id).is_working());
        assert!(port.component::<RoomStatus>(id).working);
        assert!(
            port.changes().contains(&(id, RoomChange::StartedWorking)),
            "{kind} announces it works"
        );
        for need in &def.serves {
            assert!(
                port.rooms().working(*need).any(|r| r.id() == id),
                "{kind} serves {need:?}"
            );
        }
    }
    // The checklist reads as the brief puts it.
    let id = port.designate(rect(100, 10, 104, 14), "diner");
    port.place("table_set", 100, 12, 0);
    assert_eq!(
        port.messages(id),
        [
            "Missing a counter",
            "Missing a cooker",
            "1 of 2 tables placed",
            "No cook assigned"
        ]
    );
    let id = port.designate(rect(100, 20, 104, 24), "diner");
    assert!(port.messages(id).contains(&"Missing two tables".to_owned()));
}

#[test]
fn a_room_whose_type_is_gone_says_so() {
    let mut port = Port::new();
    let id = port.designate(rect(10, 10, 12, 12), "workshop");
    port.app
        .world_mut()
        .resource_mut::<GameData>()
        .rooms
        .retain(|def| def.id != "workshop");
    port.staff(id, 1);
    assert_eq!(
        port.problems(id),
        [RoomProblem::UnknownType("workshop".into())]
    );
    assert_eq!(port.messages(id), ["Unknown room type `workshop`"]);
}

#[test]
fn too_small_and_too_narrow() {
    let mut port = Port::new();
    let small = port.designate(rect(10, 10, 12, 12), "shop");
    assert!(
        port.problems(small)
            .contains(&RoomProblem::TooSmall { tiles: 9, min: 12 })
    );
    assert!(
        !port
            .problems(small)
            .iter()
            .any(|p| matches!(p, RoomProblem::TooNarrow { .. })),
        "3 wide is wide enough"
    );
    let corridor = port.designate(rect(10, 20, 25, 21), "shop");
    let problems = port.problems(corridor);
    assert!(problems.contains(&RoomProblem::TooNarrow { width: 2, min: 3 }));
    assert!(!problems.iter().any(|p| matches!(p, RoomProblem::TooSmall { .. })));
    assert_eq!(
        RoomProblem::TooNarrow { width: 2, min: 3 }.message(),
        "Too narrow: needs a 3 by 3 space, the widest is 2 by 2"
    );
    // Growing it fixes both.
    port.floor(rect(10, 22, 12, 22));
    port.room(RoomCommand::Extend {
        room: corridor,
        rect: rect(10, 22, 12, 22),
    });
    assert!(
        !port
            .problems(corridor)
            .iter()
            .any(|p| matches!(p, RoomProblem::TooNarrow { .. }))
    );
    assert_eq!(port.record(corridor).stats().widest, 3);
}

/// A furnished 4x4 restroom at `(x, z)`, walled with a one-tile doorway one
/// tile along `side`, toilet and sink in the middle.
fn restroom(port: &mut Port, x: i32, z: i32, side: Side) -> RoomId {
    let area = rect(x, z, x + 3, z + 3);
    let id = port.designate(area, "restroom");
    port.enclose(
        area,
        Some(Doorway {
            side,
            offset: 1,
            width: 1,
        }),
    );
    port.place("toilet_stall", x + 1, z + 1, 0);
    port.place("sink_unit", x + 2, z + 2, 0);
    id
}

/// The room tile at the doorway [`restroom`] leaves.
fn door_tile(x: i32, z: i32, side: Side) -> TilePos {
    match side {
        Side::North => TilePos::new(x + 1, z, 0),
        Side::South => TilePos::new(x + 1, z + 3, 0),
        Side::West => TilePos::new(x, z + 1, 0),
        Side::East => TilePos::new(x + 3, z + 1, 0),
    }
}

#[test]
fn enclosed_rooms_in_all_four_orientations() {
    let mut port = Port::new();
    for (i, side) in Side::ALL.into_iter().enumerate() {
        let x = 10 + i as i32 * 10;
        let z = 10;
        let id = restroom(&mut port, x, z, side);
        assert_eq!(port.problems(id), [], "door on the {side:?} side");
        let entrances = port.record(id).entrances().to_vec();
        assert_eq!(entrances.len(), 1, "{side:?}");
        assert_eq!(entrances[0].side, side);
        assert_eq!(entrances[0].width(), 1);
        assert_eq!(entrances[0].kind, EntranceKind::Doorway);
        let door = door_tile(x, z, side);
        assert_eq!(entrances[0].inside_tiles().collect::<Vec<_>>(), [door]);
        let outside: Vec<TilePos> = entrances[0].outside_tiles().collect();
        assert_eq!(outside, [side.neighbour(door)], "{side:?}");
        assert_eq!(port.component::<RoomEntrances>(id).0, entrances);

        // Nothing may stand in the way of the doorway, outside or in.
        port.drain_rejections();
        port.build(BuildCommand::PlaceObject {
            def: "planter".into(),
            origin: outside[0],
            rotation: Rotation::default(),
        });
        assert_eq!(port.drain_rejections(), ["Would block a doorway"]);

        // Walled up and opened as a plain gap instead: blocking the gap from
        // outside leaves no way in, and the gap is just a hole in the wall.
        let edge = side.edge_of(door);
        let one = WallRun {
            start: edge.start(),
            axis: edge.axis,
            len: 1,
        };
        port.build(BuildCommand::RemoveWalls { run: one });
        assert_eq!(port.record(id).entrances()[0].kind, EntranceKind::Gap);
        assert_eq!(port.problems(id), [], "{side:?}: a gap is a way in too");
        let blocker = outside[0];
        port.place("planter", blocker.x, blocker.z, 0);
        assert_eq!(
            port.problems(id),
            [
                RoomProblem::NeedsWall { side, gaps: 1 },
                RoomProblem::NoEntrance
            ],
            "{side:?}"
        );
        assert_eq!(
            port.messages(id),
            [
                format!("Needs a wall on the {} side", side.label()),
                "Has no way in".to_owned()
            ]
        );
        port.unplace(blocker.x, blocker.z);
        assert_eq!(port.problems(id), [], "{side:?} recovers");

        // Taking down the whole side leaves an opening too wide for a door.
        let run = side.run_of(rect(x, z, x + 3, z + 3));
        port.build(BuildCommand::RemoveWalls { run });
        assert_eq!(
            port.problems(id),
            [RoomProblem::EntranceTooWide {
                side,
                width: 4,
                max: 2
            }],
            "{side:?}"
        );
        assert!(port.messages(id)[0].starts_with(&format!("Needs a wall on the {} side", side.label())));
        port.walls(run);
        assert_eq!(port.problems(id).last(), Some(&RoomProblem::NoEntrance), "sealed shut");
    }
}

#[test]
fn a_gap_blocked_from_inside_is_no_way_in() {
    let mut port = Port::new();
    let area = rect(10, 10, 12, 12);
    let id = port.designate(area, "restroom");
    let gap = Doorway {
        side: Side::South,
        offset: 0,
        width: 1,
    };
    for command in bay_walls_with(area, WallId(1), None, &[], Some(gap)) {
        port.build(command);
    }
    port.place("toilet_stall", 10, 12, 0);
    port.place("sink_unit", 12, 10, 0);
    assert_eq!(
        port.problems(id),
        [
            RoomProblem::NeedsWall {
                side: Side::South,
                gaps: 1
            },
            RoomProblem::NoEntrance
        ]
    );
    // A doorway there instead cannot be blocked: it is refused while the
    // toilet stands in the way, and the toilet is refused while it stands.
    let edge = TilePos::new(10, 12, 0).south_edge();
    let one = WallRun {
        start: edge.start(),
        axis: edge.axis,
        len: 1,
    };
    port.drain_rejections();
    port.build(BuildCommand::PlaceWalls {
        run: one,
        wall: WallId::DOORWAY,
    });
    assert_eq!(port.drain_rejections(), ["Toilet Stall blocks the doorway"]);
    port.unplace(10, 12);
    port.build(BuildCommand::PlaceWalls {
        run: one,
        wall: WallId::DOORWAY,
    });
    assert!(port.drain_rejections().is_empty());
    port.build(BuildCommand::PlaceObject {
        def: "toilet_stall".into(),
        origin: TilePos::new(10, 12, 0),
        rotation: Rotation::default(),
    });
    assert_eq!(port.drain_rejections(), ["Would block a doorway"]);
    port.place("toilet_stall", 11, 10, 0);
    assert_eq!(port.problems(id), [], "works through the doorway");
}

#[test]
fn open_fronted_bays_need_no_walls() {
    let mut port = Port::new();
    let area = rect(10, 10, 13, 13);
    let id = port.designate(area, "shop");
    furnish(&mut port, id, "shop", 10, 10);
    // No walls at all: a way in wherever the counter, shelf and rack leave
    // room, which is nowhere along the north row.
    assert_eq!(port.problems(id), []);
    let sides: Vec<Side> = port.record(id).entrances().iter().map(|e| e.side).collect();
    assert_eq!(sides, [Side::East, Side::South, Side::West, Side::West]);
    // Walled on three sides: one entrance, the whole open front.
    for command in bay_walls(area, WallId(1), &[Side::South], None) {
        port.build(command);
    }
    let entrances = port.record(id).entrances().to_vec();
    assert_eq!(entrances.len(), 1);
    assert_eq!((entrances[0].side, entrances[0].width()), (Side::South, 4));
    assert_eq!(port.problems(id), [], "an open-fronted shop works");
    // Walled in completely: no way in.
    port.walls(Side::South.run_of(area));
    assert_eq!(port.problems(id), [RoomProblem::NoEntrance]);
    assert!(!port.record(id).is_working());
}

#[test]
fn staff_and_quality_inputs_feed_the_room() {
    let mut port = Port::new();
    let id = port.designate(rect(10, 10, 12, 12), "snack_bar");
    port.place("service_counter", 10, 10, 0);
    port.place("drink_cabinet", 12, 10, 0);
    assert_eq!(
        port.problems(id),
        [RoomProblem::NoStaff {
            role: "clerk".into(),
            have: 0,
            need: 1
        }]
    );
    assert_eq!(port.messages(id), ["No clerk assigned"]);
    port.staff(id, 1);
    assert!(port.record(id).is_working());
    assert_eq!(port.record(id).stats().staff, 1);
    port.changes();
    port.staff(id, 0);
    assert!(!port.record(id).is_working());
    assert!(port.changes().contains(&(id, RoomChange::StoppedWorking)));
    port.staff(id, 1);

    let before = port.record(id).stats().quality;
    port.app.world_mut().write_message(SetRoomQuality {
        room: id,
        source: protocol::rooms::QualitySource::Cleanliness,
        points: -15,
    });
    port.step();
    let after = port.record(id).stats().quality;
    assert_eq!(after.cleanliness, -15);
    assert_eq!(after.total as i32, before.total as i32 - 15);
}

#[test]
fn a_room_needs_one_of_its_staff_for_each_operated_object() {
    let mut port = Port::new();
    let id = port.designate(rect(10, 10, 13, 12), "workshop");
    port.place("research_bench", 10, 10, 0);
    assert_eq!(port.record(id).stats().staff_needed, 1);
    assert_eq!(port.messages(id), ["No researcher assigned"]);

    port.place("research_bench", 12, 10, 0);
    assert_eq!(port.record(id).stats().staff_needed, 2);
    assert_eq!(
        port.problems(id),
        [RoomProblem::NoStaff {
            role: "researcher".into(),
            have: 0,
            need: 2
        }]
    );
    port.staff(id, 1);
    assert_eq!(port.messages(id), ["Needs one more researcher"]);
    port.staff(id, 2);
    assert!(port.record(id).is_working());

    // Taking a bench away takes its researcher's place with it.
    port.unplace(12, 10);
    assert_eq!(port.record(id).stats().staff_needed, 1);
    assert!(port.record(id).is_working());

    // A type's own count is the least it needs: a snack bar has nothing
    // operated and still needs its clerk.
    let bar = port.designate(rect(20, 10, 22, 12), "snack_bar");
    assert_eq!(port.record(bar).stats().staff_needed, 1);
}

// ---------------------------------------------------------------------------
// Statistics and queries

#[test]
fn statistics_count_tags_places_capacity_and_quality() {
    let mut port = Port::new();
    // Give the seats known sockets, whatever the art currently has.
    {
        let mut metas = port.app.world_mut().resource_mut::<ModelMetas>();
        let seats = |n: usize| ModelMeta {
            sockets: (1..=n)
                .map(|i| (format!("seat_{i}"), ModelSocket::default()))
                .chain([("use".to_owned(), ModelSocket::default())])
                .collect(),
            ..default()
        };
        metas.insert("table_set", seats(4));
        metas.insert("bench", seats(3));
        metas.insert("sofa", seats(2));
    }
    let id = port.designate(rect(10, 10, 16, 15), "diner");
    port.place("service_counter", 10, 10, 0);
    port.place("grill_unit", 13, 10, 0);
    port.place("table_set", 10, 12, 0);
    port.place("table_set", 13, 12, 0);
    port.place("table_set", 10, 14, 0);
    port.place("bench", 15, 15, 0);
    port.place("planter", 16, 10, 0);
    port.place("trash_bin", 16, 12, 0);
    port.staff(id, 1);
    let stats: RoomStats = port.component(id);
    assert_eq!(stats, port.record(id).stats().clone(), "the component is published");
    assert_eq!(stats.area, 42);
    assert_eq!(stats.widest, 6);
    assert_eq!(stats.objects, 8);
    assert_eq!(stats.count("table"), 3);
    assert_eq!(stats.count("seat"), 4, "three table sets and a bench");
    assert_eq!(stats.places("seat"), 4 * 3 + 3);
    assert_eq!(stats.seats, 15);
    assert_eq!(stats.service_points, 1, "the counter");
    assert_eq!(stats.capacity(RoomNeed::Hunger), 15);
    assert_eq!(stats.capacity(RoomNeed::Thirst), 15);
    assert_eq!(stats.capacity(RoomNeed::Toilet), 0);
    let tags: Vec<&str> = stats.tags.iter().map(|t| t.tag.as_str()).collect();
    assert_eq!(tags, ["bin", "cooker", "counter", "decor", "seat", "table"]);
    // Quality: tables 3 x 3, decor 4, bin 3; space (42 - 16) * 10 / 16 = 16, at most 10.
    let q = stats.quality;
    assert_eq!((q.base, q.furnishing, q.space), (40, 9 + 4 + 3, 10));
    assert_eq!(q.total, 66);
    assert!(port.record(id).is_working());
    assert_eq!(port.rooms().objects_tagged(id, "table").len(), 3);
    assert_eq!(port.rooms().objects_tagged(id, "toilet").len(), 0);
}

#[test]
fn queries_find_rooms_objects_and_entrances() {
    let mut port = Port::new();
    let area = rect(10, 10, 13, 13);
    let id = restroom(&mut port, 10, 10, Side::East);
    let rooms = port.rooms();
    assert_eq!(port.map().at(TilePos::new(11, 11, 0)), Some(id));
    assert_eq!(port.map().at(TilePos::new(14, 11, 0)), None);
    let tiles: Vec<TilePos> = rooms.tiles(id).collect();
    let mut expected: Vec<TilePos> = area.tiles().collect();
    expected.sort();
    assert_eq!(tiles, expected);
    assert_eq!(rooms.objects(id).len(), 2);
    let toilet = rooms.objects_tagged(id, "toilet")[0];
    assert_eq!(rooms.room_of_object(toilet), Some(id));
    let entrance = rooms.entrances(id)[0];
    assert_eq!(entrance.side, Side::East);
    assert_eq!(entrance.inside_tiles().collect::<Vec<_>>(), [TilePos::new(13, 11, 0)]);
    assert!(rooms.status(id).unwrap().working);
    assert_eq!(rooms.stats(id).unwrap().capacity(RoomNeed::Toilet), 1);
    let nearest = rooms.nearest(RoomNeed::Toilet, TilePos::new(20, 11, 0)).unwrap();
    assert_eq!(nearest.room, id);
    assert_eq!(nearest.distance, 20.5 - 14.0);
    assert!(rooms.nearest(RoomNeed::Hunger, TilePos::new(20, 11, 0)).is_none());
}

#[test]
fn nearest_working_room_by_need_among_many() {
    let mut port = Port::new();
    // Twenty-five snack bars on a grid; every third one not staffed.
    let mut bars = Vec::new();
    for gz in 0..5 {
        for gx in 0..5 {
            let (x, z) = (10 + gx * 20, 10 + gz * 20);
            let id = port.designate(rect(x, z, x + 2, z + 2), "snack_bar");
            port.place("service_counter", x, z, 0);
            port.place("drink_cabinet", x + 2, z, 0);
            let staffed = bars.len() % 3 != 0;
            if staffed {
                port.staff(id, 1);
            }
            bars.push((id, staffed));
        }
    }
    let rooms = port.rooms();
    let working: Vec<RoomId> = rooms.working(RoomNeed::Thirst).map(|r| r.id()).collect();
    let expected: Vec<RoomId> = bars.iter().filter(|(_, s)| *s).map(|(id, _)| *id).collect();
    assert_eq!(working, expected);
    assert_eq!(rooms.working_count(RoomNeed::Hunger), expected.len());
    let mut seed = 7u32;
    for _ in 0..200 {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let from = TilePos::new((seed >> 8) as i32 % 120, (seed >> 20) as i32 % 120, 0);
        let found = rooms.nearest(RoomNeed::Thirst, from).unwrap();
        let best = expected
            .iter()
            .map(|id| rooms.get(*id).unwrap().distance_from(from))
            .fold(f32::INFINITY, f32::min);
        assert_eq!(found.distance, best, "from {from:?}");
        assert!(rooms.get(found.room).unwrap().is_working());
    }
    // With a filter: only rooms in the left half.
    let from = TilePos::new(95, 95, 0);
    let left = rooms
        .nearest_where(RoomNeed::Thirst, from, |r| r.bounds().max_x < 60)
        .unwrap();
    assert!(rooms.get(left.room).unwrap().bounds().max_x < 60);
    // Nobody serves the toilet.
    assert!(rooms.nearest(RoomNeed::Toilet, from).is_none());
}

#[test]
fn change_messages_follow_a_room_through_its_life() {
    let mut port = Port::new();
    port.floor(rect(10, 10, 12, 12));
    port.changes();
    port.room(RoomCommand::Designate {
        rect: rect(10, 10, 12, 12),
        kind: "workshop".into(),
        name: None,
    });
    let id = port.map().at(TilePos::new(10, 10, 0)).unwrap();
    assert_eq!(port.changes(), [(id, RoomChange::Created)]);
    // Its researcher first, so the bench is all it is missing.
    port.staff(id, 1);
    port.changes();
    port.place("research_bench", 10, 10, 0);
    assert_eq!(
        port.changes(),
        [(id, RoomChange::Changed), (id, RoomChange::StartedWorking)]
    );
    port.unplace(10, 10);
    assert_eq!(
        port.changes(),
        [(id, RoomChange::Changed), (id, RoomChange::StoppedWorking)]
    );
    port.room(RoomCommand::Delete { room: id });
    assert_eq!(port.changes(), [(id, RoomChange::Deleted)]);
}

#[test]
fn bay_walls_are_ordinary_build_commands() {
    let mut port = Port::new();
    let area = rect(10, 10, 14, 13);
    port.floor(area);
    for command in bay_walls(area, WallId(1), &[Side::South], None) {
        port.build(command);
    }
    let grid = port.world().resource::<Grid>();
    for side in [Side::North, Side::East, Side::West] {
        assert!(side.run_of(area).edges().all(|e| grid.has_wall(e)), "{side:?}");
    }
    assert!(!Side::South.run_of(area).edges().any(|e| grid.has_wall(e)));
}

#[test]
fn repository_room_types_are_valid() {
    let port = Port::new();
    let data = port.world().resource::<GameData>();
    validate(data).unwrap();
    for kind in TYPES {
        let def = data.room_type(kind).unwrap_or_else(|| panic!("{kind}"));
        assert!(!def.description.is_empty());
        assert!(!def.names.is_empty());
    }
    assert_eq!(
        data.room_type("restroom").unwrap().enclosure,
        protocol::rooms::Enclosure::Enclosed
    );
    // The loose objects keep working outside rooms: tags change nothing else.
    assert!(!data.object("drink_cabinet").unwrap().stocks.is_empty());
    for (id, tag) in [
        ("drink_cabinet", "cabinet"),
        ("food_cabinet", "cabinet"),
        ("bench", "seat"),
        ("staff_locker", "locker"),
        ("research_bench", "workbench"),
        ("trash_bin", "bin"),
        ("toilet_stall", "toilet"),
        ("sink_unit", "sink"),
        ("table_set", "table"),
        ("table_set", "seat"),
        ("service_counter", "counter"),
        ("grill_unit", "cooker"),
        ("shop_shelf", "shelf"),
        ("display_rack", "shelf"),
        ("sofa", "seat"),
        ("planter", "decor"),
        ("sign_food", "sign"),
        ("sign_shop", "sign"),
        ("sign_restroom", "sign"),
    ] {
        assert!(data.object(id).unwrap().has_tag(tag), "{id} is a {tag}");
    }
    // A broken file is caught.
    let mut broken = data.clone();
    broken.rooms[0].required[0].tag = "unicorn".into();
    assert!(validate(&broken).unwrap_err().contains("unicorn"));
}

// ---------------------------------------------------------------------------
// Doorways, reach, stairs and broken objects

impl Port {
    /// A wall type on one edge.
    fn edge_wall(&mut self, edge: protocol::coords::Edge, wall: WallId) {
        self.build(BuildCommand::PlaceWalls {
            run: WallRun {
                start: edge.start(),
                axis: edge.axis,
                len: 1,
            },
            wall,
        });
    }

    fn place_at(&mut self, def: &str, tile: TilePos, turns: u8) -> Entity {
        self.build(BuildCommand::PlaceObject {
            def: def.into(),
            origin: tile,
            rotation: Rotation::quarter_turns(turns),
        });
        self.world()
            .resource::<ObjectIndex>()
            .top_at(tile)
            .unwrap_or_else(|| panic!("{def} was not placed at {tile:?}"))
    }

    fn set_broken(&mut self, entity: Entity, broken: bool) {
        if broken {
            self.app.world_mut().entity_mut(entity).insert(OutOfOrder);
        } else {
            self.app.world_mut().entity_mut(entity).remove::<OutOfOrder>();
        }
        self.step();
    }
}

#[test]
fn bay_walls_put_a_real_doorway_in() {
    let mut port = Port::new();
    let area = rect(10, 10, 13, 13);
    port.floor(area);
    let door = Doorway {
        side: Side::West,
        offset: 2,
        width: 1,
    };
    for command in bay_walls(area, WallId(1), &[], Some(door)) {
        port.build(command);
    }
    let grid = port.world().resource::<Grid>();
    let data = port.world().resource::<GameData>();
    let edge = TilePos::new(10, 12, 0).west_edge();
    assert_eq!(grid.wall(edge), WallId::DOORWAY);
    assert!(data.wall_passable(grid.wall(edge)));
    assert_eq!(data.wall(WallId::DOORWAY).unwrap().model.as_deref(), Some("door_frame"));
    let walled = Side::ALL
        .iter()
        .flat_map(|side| side.run_of(area).edges().collect::<Vec<_>>())
        .filter(|e| grid.has_wall(*e))
        .count();
    assert_eq!(walled, 16, "every edge has a wall or the doorway");
}

#[test]
fn a_restroom_works_through_a_doorway_and_stops_when_it_is_walled_up() {
    let mut port = Port::new();
    let id = restroom(&mut port, 10, 10, Side::South);
    assert!(port.record(id).is_working());
    assert!(port.record(id).is_reachable());
    let edge = Side::South.edge_of(door_tile(10, 10, Side::South));
    port.changes();
    port.edge_wall(edge, WallId(1));
    assert_eq!(port.problems(id), [RoomProblem::NoEntrance]);
    assert_eq!(port.messages(id), ["Has no way in"]);
    assert!(port.changes().contains(&(id, RoomChange::StoppedWorking)));
    port.edge_wall(edge, WallId::DOORWAY);
    assert_eq!(port.problems(id), []);
    assert!(port.changes().contains(&(id, RoomChange::StartedWorking)));
}

#[test]
fn a_room_walled_off_from_the_port_cannot_be_reached() {
    let mut port = Port::new();
    let id = restroom(&mut port, 40, 40, Side::South);
    assert_eq!(port.problems(id), []);
    let revision = port.revision(id);
    // A ring of walls well away from the room's own edges, round it and the
    // yard in front of its doorway.
    let ring = rect(35, 35, 50, 50);
    for side in Side::ALL {
        port.walls(side.run_of(ring));
    }
    assert!(port.revision(id) > revision, "followed through the map's regions");
    assert_eq!(port.problems(id), [RoomProblem::Unreachable]);
    assert_eq!(port.messages(id), ["Cannot be reached"]);
    assert!(!port.record(id).is_working() && !port.record(id).is_reachable());
    assert_eq!(port.record(id).entrances().len(), 1, "it still has a way in");
    // A wall elsewhere changes nothing for it.
    let revision = port.revision(id);
    port.walls(WallRun::between(Vertex::new(80, 80, 0), Vertex::new(90, 80, 0)));
    assert_eq!(port.revision(id), revision);
    // A doorway in the ring lets the port in again.
    port.edge_wall(TilePos::new(42, 50, 0).south_edge(), WallId::DOORWAY);
    assert_eq!(port.problems(id), []);
    assert!(port.record(id).is_working());
}

#[test]
fn broken_required_objects_are_out_of_order() {
    let mut port = Port::new();
    let (x, z) = (10, 10);
    let id = port.designate(rect(x, z, x + 4, z + 5), "diner");
    furnish(&mut port, id, "diner", x, z);
    assert!(port.record(id).is_working());
    let grill = port.world().resource::<ObjectIndex>().top_at(TilePos::new(x + 3, z, 0)).unwrap();
    port.changes();
    port.set_broken(grill, true);
    assert_eq!(port.messages(id), ["The grill is out of order"]);
    assert!(matches!(
        &port.problems(id)[0],
        RoomProblem::OutOfOrder { tag, broken: 1, .. } if tag == "cooker"
    ));
    assert!(!port.record(id).is_working());
    assert!(port.changes().contains(&(id, RoomChange::StoppedWorking)));
    assert_eq!(port.record(id).stats().out_of_order, 1);
    port.set_broken(grill, false);
    assert!(port.record(id).is_working());

    // A third table is optional: broken, it only costs quality.
    let quality = port.record(id).stats().quality.furnishing;
    let spare = port.place("table_set", x, z + 4, 0);
    let more = port.record(id).stats().quality.furnishing;
    assert_eq!(more, quality + 3);
    let seats = port.record(id).stats().capacity(RoomNeed::Hunger);
    port.set_broken(spare, true);
    assert!(port.record(id).is_working(), "two tables still work");
    assert_eq!(port.record(id).stats().quality.furnishing, quality);
    assert!(port.record(id).stats().capacity(RoomNeed::Hunger) < seats, "nobody sits at it");
    // Two broken leaves one working of the two it needs.
    let table = port.world().resource::<ObjectIndex>().top_at(TilePos::new(x, z + 2, 0)).unwrap();
    port.set_broken(table, true);
    assert_eq!(port.messages(id), ["Two tables are out of order"]);
    assert!(!port.record(id).is_working());
}

#[test]
fn stairs_in_and_beside_rooms() {
    let mut port = Port::new();
    let ground = rect(30, 4, 50, 24);
    port.floor(ground);
    let up = |r: TileRect| TileRect { level: 1, ..r };
    port.floor(up(ground));
    // Stairs at (41, 11) facing +Z: tiles z = 11..=14, entry (41, 15),
    // landing (41, 10) upstairs, stairwell (41, 11..=14) upstairs.
    let stairs = port.place("stairs", 41, 11, 0);
    let layout = protocol::build::StairsLayout::of(
        port.world().resource::<ObjectIndex>().get(stairs).unwrap(),
    );
    assert_eq!((layout.entry, layout.landing), (TilePos::new(41, 15, 0), TilePos::new(41, 10, 1)));

    // A ground room round the stairs: they stand in it, their tiles are no
    // floor to use, and the walk up is a way out of it.
    let below = rect(40, 10, 42, 15);
    let id = port.room_at(below, "lounge");
    let stats = port.record(id).stats().clone();
    assert_eq!(stats.area, 18);
    assert_eq!(stats.widest, 1, "the flight splits it into two narrow strips");
    assert!(port.problems(id).contains(&RoomProblem::TooNarrow { width: 1, min: 3 }));
    let kinds: Vec<EntranceKind> = port.record(id).entrances().iter().map(|e| e.kind).collect();
    assert!(kinds.contains(&EntranceKind::Stairs), "{kinds:?}");

    // The stairwell is a hole: no room upstairs can take it.
    let hole = TileRect::from_corners(TilePos::new(41, 11, 1), TilePos::new(41, 12, 1));
    assert_eq!(
        port.room(RoomCommand::Designate {
            rect: hole,
            kind: "lounge".into(),
            name: None
        })
        .as_deref(),
        Some("Needs floor first: 2 tiles are bare")
    );

    // An enclosed room upstairs round the landing: the top of the stairs is
    // its way in, and through it the port reaches it.
    let above = TileRect::from_corners(TilePos::new(40, 8, 1), TilePos::new(42, 10, 1));
    let loo = port.room_at(above, "restroom");
    for command in bay_walls(above, WallId(1), &[], None) {
        port.build(command); // the wall across the top is refused and skipped
    }
    port.place_at("toilet_stall", TilePos::new(40, 8, 1), 0);
    port.place_at("sink_unit", TilePos::new(42, 8, 1), 0);
    assert_eq!(port.problems(loo), [], "{:?}", port.messages(loo));
    let entrances = port.record(loo).entrances().to_vec();
    assert_eq!(entrances.len(), 1);
    assert_eq!(entrances[0].kind, EntranceKind::Stairs);
    assert_eq!(entrances[0].inside_tiles().collect::<Vec<_>>(), [layout.landing]);
    assert!(port.record(loo).is_reachable());
    // A doorway across the top is allowed and still the way in.
    port.edge_wall(layout.back_edge(), WallId::DOORWAY);
    assert_eq!(port.problems(loo), []);
    assert_eq!(port.record(loo).entrances()[0].kind, EntranceKind::Stairs);
    // Bulldozing the stairs leaves it with no way in.
    port.unplace(41, 12);
    assert_eq!(port.problems(loo).last(), Some(&RoomProblem::NoEntrance));
}

impl Port {
    /// Designates an already floored rectangle.
    fn room_at(&mut self, rect: TileRect, kind: &str) -> RoomId {
        let refusal = self.room(RoomCommand::Designate {
            rect,
            kind: kind.into(),
            name: None,
        });
        assert_eq!(refusal, None, "designating {kind}");
        self.map()
            .at(TilePos::new(rect.min_x, rect.min_z, rect.level))
            .expect("room")
    }
}

#[test]
fn nearest_is_measured_to_the_way_in() {
    let mut port = Port::new();
    // An L-shaped lounge: a bar along the top, a leg down the left, walled
    // all round but for one doorway at the far end of the bar.
    let bar = rect(10, 10, 19, 12);
    let leg = rect(10, 13, 12, 19);
    let id = port.designate(bar, "lounge");
    port.floor(leg);
    port.room(RoomCommand::Extend { room: id, rect: leg });
    for (a, b) in [
        ((10, 10), (20, 10)),
        ((20, 10), (20, 13)),
        ((13, 13), (20, 13)),
        ((13, 13), (13, 20)),
        ((10, 20), (13, 20)),
        ((10, 10), (10, 20)),
    ] {
        port.walls(WallRun::between(Vertex::new(a.0, a.1, 0), Vertex::new(b.0, b.1, 0)));
    }
    port.edge_wall(TilePos::new(19, 11, 0).east_edge(), WallId::DOORWAY);
    port.place("sofa", 14, 10, 0);
    port.place("bench", 11, 15, 0);
    port.place("planter", 11, 18, 0);
    assert_eq!(port.problems(id), [], "{:?}", port.messages(id));
    let record = port.record(id);
    assert_eq!(record.entrances().len(), 1);
    // In the notch of the L: inside its bounding box, but the way in is
    // round the corner.
    let notch = TilePos::new(16, 17, 0);
    assert_eq!(record.bounds(), rect(10, 10, 19, 19));
    let far = (3.5f32 * 3.5 + 5.5 * 5.5).sqrt();
    assert!((record.distance_from(notch) - far).abs() < 1e-5);
    assert_eq!(record.distance_from(TilePos::new(11, 18, 0)), 0.0, "inside");
    assert_eq!(
        port.rooms().nearest(RoomNeed::Rest, notch).map(|n| n.room),
        Some(id)
    );
    // A small open lounge beside the notch is nearer by its way in, though
    // its bounding box is further than the L's.
    let other = port.designate(rect(22, 16, 25, 19), "lounge");
    port.place("sofa", 23, 16, 0);
    port.place("bench", 23, 18, 0);
    port.place("planter", 25, 19, 0);
    assert!(port.record(other).is_working());
    let nearest = port.rooms().nearest(RoomNeed::Rest, notch).unwrap();
    assert_eq!(nearest.room, other);
    assert_eq!(nearest.distance, 22.0 - 16.5);
}

#[test]
fn room_types_name_real_staff_roles_and_how_messy_they_get() {
    let port = Port::new();
    let data = port.world().resource::<GameData>();
    for def in &data.rooms {
        if let Some(staff) = &def.staff {
            let role = def.staff_role().unwrap_or_else(|| panic!("{}", staff.role));
            assert!(role.works_in_rooms(), "{}", def.id);
        }
        assert!(def.mess_multiplier > 0.0, "{}", def.id);
    }
    let mess = |id: &str| data.room_type(id).unwrap().mess_multiplier;
    assert!(mess("restroom") > mess("diner") && mess("diner") > 1.0);
    assert!(mess("lounge") < 1.0 && mess("lounge") < mess("shop"));
    // Typos are caught when the data loads.
    let mut typo = data.clone();
    let shop = typo.rooms.iter_mut().find(|d| d.id == "shop").unwrap();
    shop.staff.as_mut().unwrap().role = "clerkk".into();
    assert!(validate(&typo).unwrap_err().contains("clerkk"));
    let mut janitor = data.clone();
    let shop = janitor.rooms.iter_mut().find(|d| d.id == "shop").unwrap();
    shop.staff.as_mut().unwrap().role = "janitor".into();
    assert!(validate(&janitor).unwrap_err().contains("do not work in rooms"));
    let mut messy = data.clone();
    messy.rooms[0].mess_multiplier = -1.0;
    assert!(validate(&messy).unwrap_err().contains("mess_multiplier"));
}

// ---------------------------------------------------------------------------
// Back kitchens

/// A diner at (10, 10)-(14, 14) with a counter and two tables but no
/// cooker, and a kitchen of 4 by 3 north of it at (10, 7)-(13, 9), open to
/// it along the shared edge. Returns (diner, kitchen).
fn diner_and_kitchen(port: &mut Port) -> (RoomId, RoomId) {
    let diner = port.designate(rect(10, 10, 14, 14), "diner");
    port.place("service_counter", 10, 11, 0);
    port.place("table_set", 10, 12, 0);
    port.place("table_set", 13, 12, 0);
    let kitchen = port.designate(rect(10, 7, 13, 9), "kitchen");
    (diner, kitchen)
}

#[test]
fn a_working_kitchen_next_door_cooks_for_a_diner_with_no_cooker() {
    let mut port = Port::new();
    let (diner, kitchen) = diner_and_kitchen(&mut port);
    assert_eq!(port.record(diner).kitchen(), Some(kitchen));
    assert_eq!(port.component::<RoomStats>(diner).kitchen, Some(kitchen));
    assert_eq!(port.rooms().supplied_by(kitchen).collect::<Vec<_>>(), [diner]);
    // The kitchen has nothing yet: the diner waits on it, and leaves the
    // cook to the kitchen's own checklist.
    assert_eq!(port.problems(diner), [RoomProblem::KitchenNotWorking]);
    assert_eq!(port.messages(diner), ["The kitchen next door is not working"]);
    assert!(port.rooms().kitchen_for(diner).is_none());

    furnish(&mut port, kitchen, "kitchen", 10, 7);
    assert!(port.record(kitchen).is_working(), "{:?}", port.problems(kitchen));
    assert_eq!(port.problems(diner), [], "the kitchen's cooker and cook count");
    assert!(port.record(diner).is_working());
    assert_eq!(port.rooms().kitchen_for(diner).map(|k| k.id()), Some(kitchen));
    assert_eq!(port.rooms().order_rooms(kitchen), [diner]);
    assert_eq!(port.rooms().order_rooms(diner), [diner]);
    // The kitchen is staff only and serves nobody itself.
    assert!(!RoomNeed::ALL.iter().any(|&need| port.rooms().working(need).any(|r| r.id() == kitchen)));

    // The kitchen's cook goes: both stop working.
    port.changes();
    port.staff(kitchen, 0);
    assert!(!port.record(kitchen).is_working());
    assert_eq!(port.problems(diner), [RoomProblem::KitchenNotWorking]);
    assert!(port.changes().contains(&(diner, RoomChange::StoppedWorking)));
}

#[test]
fn a_diner_with_its_own_cooker_works_without_its_kitchen() {
    let mut port = Port::new();
    let (diner, kitchen) = diner_and_kitchen(&mut port);
    port.place("grill_unit", 12, 10, 0);
    assert_eq!(
        port.messages(diner),
        ["No cook assigned"],
        "with a cooker of its own it needs its own cook while the kitchen is shut"
    );
    port.staff(diner, 1);
    assert!(port.record(diner).is_working());
    assert_eq!(port.record(diner).kitchen(), Some(kitchen));
}

#[test]
fn a_solid_wall_between_them_cuts_the_kitchen_off_and_a_doorway_joins_it() {
    let mut port = Port::new();
    let (diner, kitchen) = diner_and_kitchen(&mut port);
    furnish(&mut port, kitchen, "kitchen", 10, 7);
    assert!(port.record(diner).is_working());
    let shared = WallRun {
        start: Vertex::new(10, 10, 0),
        axis: protocol::coords::EdgeAxis::X,
        len: 4,
    };
    port.walls(shared);
    assert_eq!(port.record(diner).kitchen(), None);
    assert!(port.rooms().supplied_by(kitchen).next().is_none());
    assert!(port.problems(diner).iter().any(missing("cooker")));
    // Cut a pass through the wall: a doorway in place of one panel.
    let pass = WallRun {
        start: Vertex::new(11, 10, 0),
        axis: protocol::coords::EdgeAxis::X,
        len: 1,
    };
    port.build(BuildCommand::RemoveWalls { run: pass });
    port.build(BuildCommand::PlaceWalls {
        run: WallRun {
            start: Vertex::new(11, 10, 0),
            axis: protocol::coords::EdgeAxis::X,
            len: 1,
        },
        wall: WallId::DOORWAY,
    });
    assert_eq!(port.record(diner).kitchen(), Some(kitchen), "a doorway is a pass");
    assert!(port.record(diner).is_working(), "{:?}", port.problems(diner));
}

#[test]
fn undesignating_or_retyping_the_kitchen_leaves_the_diner_short() {
    let mut port = Port::new();
    let (diner, kitchen) = diner_and_kitchen(&mut port);
    furnish(&mut port, kitchen, "kitchen", 10, 7);
    assert!(port.record(diner).is_working());

    assert_eq!(
        port.room(RoomCommand::SetType {
            room: kitchen,
            kind: "workshop".into(),
        }),
        None
    );
    assert_eq!(port.record(diner).kitchen(), None);
    assert!(port.problems(diner).iter().any(missing("cooker")));

    assert_eq!(
        port.room(RoomCommand::SetType {
            room: kitchen,
            kind: "kitchen".into(),
        }),
        None
    );
    assert_eq!(port.record(diner).kitchen(), Some(kitchen));
    port.staff(kitchen, 1);
    assert!(port.record(diner).is_working(), "{:?}", port.problems(diner));

    assert_eq!(port.room(RoomCommand::Delete { room: kitchen }), None);
    assert_eq!(port.record(diner).kitchen(), None);
    assert!(port.problems(diner).iter().any(missing("cooker")));
}

#[test]
fn a_kitchen_designated_after_the_diner_links_up_and_sales_book_to_the_diner() {
    let mut port = Port::new();
    let diner = port.designate(rect(10, 10, 14, 14), "diner");
    let kitchen = port.designate(rect(10, 7, 13, 9), "kitchen");
    assert_eq!(port.record(diner).kitchen(), Some(kitchen));
    let fryer = port.place("deep_fryer", 10, 7, 0);
    port.place("prep_counter", 11, 7, 0);
    assert_eq!(port.rooms().room_of_object(fryer), Some(kitchen));
    assert_eq!(
        port.rooms().books_for(fryer, Some(TilePos::new(11, 11, 0))),
        Some(diner)
    );
    assert_eq!(port.rooms().books_for(fryer, None), Some(diner));
    let counter = port.place("service_counter", 10, 10, 0);
    assert_eq!(port.rooms().books_for(counter, None), Some(diner));
}
