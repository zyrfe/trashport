use super::*;
use protocol::coords::{Rotation, TileRect, Vertex, WallRun};
use protocol::defs::{AssetCategory, FloorDef, MapDef, ObjectDef, WallDef};

fn data() -> GameData {
    let object = |id: &str, footprint: (u8, u8), layer: ObjectLayer| ObjectDef {
        id: id.into(),
        name: id.replace('_', " "),
        category: AssetCategory::Props,
        model: None,
        footprint,
        blocks_movement: layer == ObjectLayer::Standard,
        cost: 100,
        layer,
    };
    GameData {
        objects: vec![
            object("cabinet", (1, 1), ObjectLayer::Standard),
            object("counter", (2, 1), ObjectLayer::Standard),
            object("tank", (3, 2), ObjectLayer::Standard),
            object("pad", (4, 4), ObjectLayer::Ground),
        ],
        floors: vec![FloorDef {
            id: "concrete".into(),
            name: "Concrete".into(),
            color: (0, 0, 0),
            cost: 10,
        }],
        walls: vec![WallDef {
            id: "panel".into(),
            name: "Panel".into(),
            color: (0, 0, 0),
            cost: 40,
        }],
        maps: vec![MapDef {
            id: "test".into(),
            name: "Test".into(),
            size: (64, 64),
            levels: 2,
            start_focus: (0.0, 0.0),
        }],
    }
}

/// Owns everything a [`BuildContext`] borrows.
struct Fixture {
    grid: Grid,
    site: Site,
    data: GameData,
    objects: ObjectIndex,
    next_entity: u32,
}

impl Fixture {
    fn new() -> Self {
        let data = data();
        Self {
            grid: Grid::default(),
            site: Site::from_map(&data.maps[0]),
            data,
            objects: ObjectIndex::default(),
            next_entity: 1,
        }
    }

    fn ctx(&self) -> BuildContext<'_> {
        BuildContext {
            grid: &self.grid,
            site: &self.site,
            data: &self.data,
            objects: &self.objects,
        }
    }

    fn plan(&self, command: BuildCommand) -> Result<BuildPlan, BuildRejection> {
        plan(&self.ctx(), &command, None)
    }

    /// Plans and applies a command without a world.
    fn run(&mut self, command: BuildCommand) -> Result<BuildPlan, BuildRejection> {
        let plan = self.plan(command)?;
        for change in &plan.changes {
            match change {
                BuildChange::Floor { tile, floor } => {
                    self.grid.set_floor(*tile, *floor);
                }
                BuildChange::Wall { edge, wall } => {
                    self.grid.set_wall(*edge, *wall);
                }
                BuildChange::SpawnObject(object) => {
                    let entity = Entity::from_raw_u32(self.next_entity).unwrap();
                    self.next_entity += 1;
                    self.objects.insert(entity, object.clone());
                }
                BuildChange::DespawnObject { entity, .. } => self.objects.remove(*entity),
            }
        }
        Ok(plan)
    }
}

const CONCRETE: FloorId = FloorId(1);
const PANEL: WallId = WallId(1);

fn floor(min: (i32, i32), max: (i32, i32), level: Level) -> BuildCommand {
    BuildCommand::PlaceFloor {
        rect: TileRect::from_corners(
            TilePos::new(min.0, min.1, level),
            TilePos::new(max.0, max.1, level),
        ),
        floor: CONCRETE,
    }
}

fn place(def: &str, x: i32, z: i32, level: Level, turns: u8) -> BuildCommand {
    BuildCommand::PlaceObject {
        def: def.into(),
        origin: TilePos::new(x, z, level),
        rotation: Rotation::quarter_turns(turns),
    }
}

fn walls(a: (i32, i32), b: (i32, i32), level: Level) -> BuildCommand {
    BuildCommand::PlaceWalls {
        run: WallRun::between(Vertex::new(a.0, a.1, level), Vertex::new(b.0, b.1, level)),
        wall: PANEL,
    }
}

#[test]
fn floor_rect_costs_per_tile_and_skips_what_is_done() {
    let mut f = Fixture::new();
    let plan = f.run(floor((0, 0), (3, 2), 0)).unwrap();
    assert_eq!(plan.changes.len(), 12);
    assert_eq!(plan.cost, 120);
    // Overlapping rectangle only pays for the new tiles.
    let plan = f.run(floor((2, 0), (5, 2), 0)).unwrap();
    assert_eq!(plan.changes.len(), 6);
    // Fully built: rejected with nothing to change.
    assert_eq!(
        f.plan(floor((0, 0), (1, 1), 0)),
        Err(BuildRejection::NothingToChange)
    );
}

#[test]
fn bounds_and_levels_are_checked() {
    let f = Fixture::new();
    assert_eq!(
        f.plan(floor((-3, -3), (-1, -1), 0)),
        Err(BuildRejection::OutOfBounds)
    );
    // Partly outside: the inside part is built, the rest skipped.
    let plan = f.plan(floor((62, 0), (65, 0), 0)).unwrap();
    assert_eq!(plan.changes.len(), 2);
    assert_eq!(plan.skipped.len(), 2);
    assert_eq!(
        f.plan(floor((0, 0), (1, 1), 2)),
        Err(BuildRejection::NoSuchLevel(2))
    );
    assert_eq!(
        f.plan(place("tank", 62, 0, 0, 0)),
        Err(BuildRejection::OutOfBounds)
    );
}

#[test]
fn upper_floors_need_support_and_hold_up_what_is_above() {
    let mut f = Fixture::new();
    assert_eq!(
        f.plan(floor((0, 0), (3, 3), 1)),
        Err(BuildRejection::NeedsSupport)
    );
    f.run(floor((0, 0), (1, 1), 0)).unwrap();
    // Only the supported part of the upper rectangle is built.
    let plan = f.run(floor((0, 0), (3, 3), 1)).unwrap();
    assert_eq!(plan.changes.len(), 4);
    // The ground floor under it cannot be removed now.
    let remove = BuildCommand::RemoveFloor {
        rect: TileRect::single(TilePos::new(0, 0, 0)),
    };
    assert_eq!(f.plan(remove), Err(BuildRejection::SupportsFloorAbove));
}

#[test]
fn footprints_rotate_and_overlap() {
    let mut f = Fixture::new();
    let plan = f.run(place("tank", 10, 10, 0, 1)).unwrap();
    let BuildChange::SpawnObject(tank) = &plan.changes[0] else {
        panic!("expected a spawn");
    };
    // 3x2 turned a quarter is 2 wide and 3 deep.
    assert_eq!((tank.size.w, tank.size.d), (2, 3));
    assert!(tank.covers(TilePos::new(11, 12, 0)));
    assert!(!tank.covers(TilePos::new(12, 10, 0)));
    assert_eq!(
        f.plan(place("cabinet", 11, 12, 0, 0)),
        Err(BuildRejection::Overlaps("tank".into()))
    );
    assert!(f.plan(place("cabinet", 12, 12, 0, 0)).is_ok());
    // The counter is 2x1: at (9, 10) it reaches into the tank.
    assert!(matches!(
        f.plan(place("counter", 9, 10, 0, 0)),
        Err(BuildRejection::Overlaps(_))
    ));
    assert!(f.plan(place("counter", 8, 10, 0, 0)).is_ok());
}

#[test]
fn ground_objects_share_tiles_with_standing_ones() {
    let mut f = Fixture::new();
    f.run(place("pad", 20, 20, 0, 0)).unwrap();
    // A cabinet can stand on the pad, another pad cannot overlap it.
    assert!(f.run(place("cabinet", 20, 20, 0, 0)).is_ok());
    assert!(matches!(
        f.plan(place("pad", 22, 22, 0, 0)),
        Err(BuildRejection::Overlaps(_))
    ));
    // Removing at a shared tile takes the standing object first.
    let plan = f
        .run(BuildCommand::RemoveObject {
            tile: TilePos::new(20, 20, 0),
        })
        .unwrap();
    let BuildChange::DespawnObject { object, .. } = &plan.changes[0] else {
        panic!("expected a despawn");
    };
    assert_eq!(object.def, "cabinet");
}

#[test]
fn walls_and_footprints_exclude_each_other() {
    let mut f = Fixture::new();
    // A wall along x = 5 from z = 0 to z = 4.
    let plan = f.run(walls((5, 0), (5, 4), 0)).unwrap();
    assert_eq!(plan.changes.len(), 4);
    assert_eq!(plan.cost, 160);
    // A 2x1 counter across the wall line is blocked; beside it is fine.
    assert_eq!(
        f.plan(place("counter", 4, 1, 0, 0)),
        Err(BuildRejection::WallInTheWay)
    );
    assert!(f.run(place("counter", 5, 1, 0, 0)).is_ok());
    // A wall through the middle of the counter is skipped; its boundary is fine.
    assert_eq!(
        f.plan(walls((6, 1), (6, 2), 0)),
        Err(BuildRejection::ObjectInTheWay)
    );
    assert!(f.plan(walls((7, 1), (7, 2), 0)).is_ok());
}

#[test]
fn upper_walls_and_objects_need_floor() {
    let mut f = Fixture::new();
    assert_eq!(
        f.plan(walls((0, 1), (2, 1), 1)),
        Err(BuildRejection::NeedsFloor)
    );
    assert_eq!(
        f.plan(place("cabinet", 0, 0, 1, 0)),
        Err(BuildRejection::NeedsFloor)
    );
    f.run(floor((0, 0), (3, 3), 0)).unwrap();
    f.run(floor((0, 0), (3, 3), 1)).unwrap();
    // The outermost grid line is off limits: one side is outside the site.
    assert_eq!(
        f.plan(walls((0, 0), (2, 0), 1)),
        Err(BuildRejection::OutOfBounds)
    );
    assert!(f.run(walls((0, 1), (2, 1), 1)).is_ok());
    assert!(f.run(place("cabinet", 1, 1, 1, 0)).is_ok());
    // Upstairs floor under the cabinet or a wall stays.
    let remove = |x, z| BuildCommand::RemoveFloor {
        rect: TileRect::single(TilePos::new(x, z, 1)),
    };
    assert_eq!(f.plan(remove(1, 1)), Err(BuildRejection::SupportsObject));
    assert_eq!(f.plan(remove(0, 0)), Err(BuildRejection::SupportsWall));
    assert!(f.plan(remove(3, 3)).is_ok());
}

/// The server system applies commands in order and calls the hooks.
#[test]
fn server_applies_commands_through_the_hooks() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, net::NetPlugin::default(), BuildPlugin));
    app.insert_resource(data())
        .init_resource::<Grid>()
        .insert_resource(Site::from_map(&data().maps[0]));
    // Refuse anything over 500 credits, the way the economy will.
    app.add_observer(|mut request: On<BuildRequest>| {
        if request.cost() > 500 {
            request.event_mut().refuse("Not enough money");
        }
    });
    #[derive(Resource, Default)]
    struct Spent(i64);
    app.init_resource::<Spent>();
    app.add_observer(|applied: On<BuildApplied>, mut spent: ResMut<Spent>| {
        spent.0 += applied.cost;
    });
    app.update();

    let send = |app: &mut App, message: BuildCommand| {
        app.world_mut().write_message(FromClient {
            client_id: ClientId::Server,
            message,
        });
    };
    send(&mut app, floor((0, 0), (1, 1), 0));
    send(&mut app, place("cabinet", 0, 0, 0, 0));
    // Same tile again: must see the first cabinet even within one frame.
    send(&mut app, place("cabinet", 0, 0, 0, 0));
    // Too expensive: 26 x 26 tiles of concrete.
    send(&mut app, floor((10, 10), (35, 35), 0));
    app.update();

    let world = app.world_mut();
    assert_eq!(world.resource::<Grid>().count(grid::Layer::Floor), 4);
    assert_eq!(world.resource::<ObjectIndex>().len(), 1);
    let mut placed = world.query::<&PlacedObject>();
    assert_eq!(placed.iter(world).count(), 1);
    assert_eq!(world.resource::<Spent>().0, 40 + 100);
    let rejections = world.resource::<Messages<ToClients<CommandRejected>>>();
    let reasons: Vec<_> = rejections
        .iter_current_update_messages()
        .map(|m| m.message.reason.clone())
        .collect();
    assert_eq!(reasons, ["Overlaps cabinet", "Not enough money"]);
}
