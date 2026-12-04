use super::*;
use protocol::build::StairsLayout;
use protocol::coords::{Rotation, TileRect, Vertex, WallRun};
use protocol::defs::{AssetCategory, FloorDef, MapDef, ObjectDef, ObjectKind, WallDef};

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
        kind: Default::default(),
        stocks: Vec::new(),
        tags: Vec::new(),
        buildable: true,
        operated: false,
    };
    GameData {
        objects: vec![
            object("cabinet", (1, 1), ObjectLayer::Standard),
            object("counter", (2, 1), ObjectLayer::Standard),
            object("tank", (3, 2), ObjectLayer::Standard),
            object("pad", (4, 4), ObjectLayer::Ground),
            object("rug", (1, 1), ObjectLayer::Ground),
            ObjectDef {
                kind: ObjectKind::Stairs,
                cost: 400,
                ..object("stairs", (1, 4), ObjectLayer::Standard)
            },
            ObjectDef {
                kind: ObjectKind::Stairs,
                cost: 700,
                ..object("stairs_wide", (2, 4), ObjectLayer::Standard)
            },
        ],
        floors: vec![FloorDef {
            id: "concrete".into(),
            name: "Concrete".into(),
            color: (0, 0, 0),
            cost: 10,
        }],
        walls: vec![
            WallDef {
                id: "panel".into(),
                name: "Panel".into(),
                color: (0, 0, 0),
                cost: 40,
                passable: false,
                model: None,
                hatch_panel: None,
            },
            WallDef {
                id: "doorway".into(),
                name: "Doorway".into(),
                color: (0, 0, 0),
                cost: 60,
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

/// Owns everything a [`BuildContext`] borrows.
struct Fixture {
    grid: Grid,
    site: Site,
    data: GameData,
    objects: ObjectIndex,
    next_entity: u32,
    metas: content::ModelMetas,
}

impl Fixture {
    fn new() -> Self {
        Self::with_levels(2)
    }

    fn with_levels(levels: Level) -> Self {
        let mut data = data();
        data.maps[0].levels = levels;
        Self {
            grid: Grid::default(),
            site: Site::from_map(&data.maps[0]),
            data,
            objects: ObjectIndex::default(),
            next_entity: 1,
            metas: Default::default(),
        }
    }

    fn ctx(&self) -> BuildContext<'_> {
        BuildContext {
            grid: &self.grid,
            metas: &self.metas,
        moving: None,
            site: &self.site,
            data: &self.data,
            objects: &self.objects,
            plans: None,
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
                BuildChange::MoveObject { entity, object, .. } => self.objects.insert(*entity, object.clone()),
                BuildChange::DespawnObject { entity, .. } => self.objects.remove(*entity),
                BuildChange::CancelBlueprint { .. } => unreachable!("this harness plans no blueprints"),
            }
        }
        Ok(plan)
    }
}

const CONCRETE: FloorId = FloorId(1);
const PANEL: WallId = WallId(1);
const DOOR: WallId = WallId(2);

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

/// A doorway on one edge.
fn doorway(edge: Edge) -> BuildCommand {
    BuildCommand::PlaceWalls {
        run: WallRun {
            start: edge.start(),
            axis: edge.axis,
            len: 1,
        },
        wall: DOOR,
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

#[test]
fn staffed_construction_lays_out_blueprints_and_calls_them_off() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, net::NetPlugin::default(), BuildPlugin));
    app.insert_resource(data())
        .init_resource::<Grid>()
        .insert_resource(Site::from_map(&data().maps[0]))
        .insert_resource(Construction::Staffed);
    #[derive(Resource, Default)]
    struct Books {
        spent: i64,
        refunded: i64,
    }
    app.init_resource::<Books>();
    app.add_observer(|applied: On<BuildApplied>, mut books: ResMut<Books>| {
        books.spent += applied.cost;
        for change in &applied.changes {
            if let BuildChange::CancelBlueprint { refund, .. } = change {
                books.refunded += refund;
            }
        }
    });
    app.update();
    let send = |app: &mut App, message: BuildCommand| {
        app.world_mut().write_message(FromClient {
            client_id: ClientId::Server,
            message,
        });
        app.update();
    };
    // Takes the refusals sent so far, so each check sees only its command's.
    let reasons = |app: &mut App| -> Vec<String> {
        app.world_mut()
            .resource_mut::<Messages<ToClients<CommandRejected>>>()
            .drain()
            .map(|m| m.message.reason)
            .collect()
    };

    send(&mut app, floor((0, 0), (1, 1), 0));
    send(&mut app, place("cabinet", 0, 0, 0, 0));
    assert_eq!(app.world().resource::<Grid>().count(grid::Layer::Floor), 0);
    assert_eq!(app.world().resource::<ObjectIndex>().len(), 0);
    assert_eq!(app.world().resource::<Blueprints>().len(), 5);
    assert_eq!(app.world().resource::<Books>().spent, 40 + 100);

    // Planned work counts: the cabinet is in the way, the floor is planned.
    reasons(&mut app);
    send(&mut app, place("cabinet", 0, 0, 0, 0));
    assert_eq!(reasons(&mut app), ["Overlaps cabinet"]);
    send(&mut app, floor((0, 0), (0, 0), 0));
    assert_eq!(reasons(&mut app), ["Work is already planned here"]);

    // Bulldozing planned work calls it off for all it cost.
    send(&mut app, remove_at(0, 0, 0));
    send(&mut app, remove_floor(1, 1, 0));
    assert_eq!(app.world().resource::<Blueprints>().len(), 3);
    assert_eq!(app.world().resource::<Books>().refunded, 100 + 10);

    // A standing object marked for demolition is gone as planned: the
    // tile takes new work while the object still stands.
    app.insert_resource(Construction::Instant);
    send(&mut app, place("cabinet", 5, 5, 0, 0));
    app.insert_resource(Construction::Staffed);
    send(&mut app, remove_at(5, 5, 0));
    assert_eq!(app.world().resource::<ObjectIndex>().len(), 1);
    reasons(&mut app);
    send(&mut app, place("rug", 5, 5, 0, 0));
    send(&mut app, place("cabinet", 5, 5, 0, 0));
    assert_eq!(reasons(&mut app), Vec::<String>::new());
    let mut query = app.world_mut().query::<&Blueprint>();
    let demolitions = query
        .iter(app.world())
        .filter(|b| matches!(b.work, protocol::build::BlueprintWork::Demolish { .. }))
        .count();
    assert_eq!(demolitions, 1);
}

// ---------------------------------------------------------------------------
// Stairs

/// Floor from (x0, 0) to (20, 20) on the ground and every level above it.
fn slab(f: &mut Fixture, x0: i32, levels: Level) {
    for level in 0..levels {
        f.run(floor((x0, 0), (20, 20), level)).unwrap();
    }
}

fn stairs(x: i32, z: i32, level: Level, turns: u8) -> BuildCommand {
    place("stairs", x, z, level, turns)
}

fn layout_of(command: &BuildCommand) -> StairsLayout {
    let BuildCommand::PlaceObject {
        origin, rotation, ..
    } = command
    else {
        panic!("not a placement");
    };
    StairsLayout::new(
        *origin,
        protocol::defs::Footprint::new(1, 4).rotated(*rotation),
        *rotation,
    )
}

fn refusal(f: &Fixture, command: BuildCommand) -> StairsRejection {
    match f.plan(command) {
        Err(BuildRejection::Stairs(reason)) => reason,
        other => panic!("expected a stairs refusal, got {other:?}"),
    }
}

fn remove_at(x: i32, z: i32, level: Level) -> BuildCommand {
    BuildCommand::RemoveObject {
        tile: TilePos::new(x, z, level),
    }
}

fn remove_floor(x: i32, z: i32, level: Level) -> BuildCommand {
    BuildCommand::RemoveFloor {
        rect: TileRect::single(TilePos::new(x, z, level)),
    }
}

const BLOCKS: BuildRejection = BuildRejection::Stairs(StairsRejection::BlocksStairs);

#[test]
fn stairs_cut_their_stairwell_at_every_rotation() {
    for turns in 0..4 {
        let mut f = Fixture::new();
        slab(&mut f, 0, 2);
        let command = stairs(8, 8, 0, turns);
        let layout = layout_of(&command);
        let plan = f.run(command).unwrap();
        assert_eq!(plan.cost, 400, "the cut is free");
        let cut: Vec<TilePos> = plan
            .changes
            .iter()
            .filter_map(|change| match change {
                BuildChange::Floor { tile, floor } if floor.is_none() => Some(*tile),
                _ => None,
            })
            .collect();
        assert_eq!(cut, layout.stairwell().collect::<Vec<_>>(), "turns {turns}");
        let Some(BuildChange::SpawnObject(object)) = plan.changes.last() else {
            panic!("the stairs are spawned last");
        };
        assert_eq!(StairsLayout::of(object), layout);
        assert!(layout.tiles().all(|tile| object.covers(tile)));
        for tile in layout.stairwell() {
            assert!(!f.grid.has_floor(tile));
        }
        assert!(f.grid.has_floor(layout.landing));

        let ctx = f.ctx();
        let found = ctx.stairs_on(layout.front).expect("stairs on their tiles");
        assert_eq!(found.layout, layout);
        assert_eq!(ctx.stairs_ending_at(layout.entry), vec![found]);
        assert_eq!(ctx.stairs_ending_at(layout.landing), vec![found]);
        assert!(
            layout
                .stairwell()
                .all(|t| ctx.stairs_below(t) == Some(found))
        );
        assert!(ctx.stairs_ending_at(layout.front).is_empty());
    }
}

#[test]
fn stairs_into_an_open_stairwell_cut_only_what_is_there() {
    let mut f = Fixture::new();
    f.run(floor((0, 0), (20, 20), 0)).unwrap();
    // Upstairs floor reaches z = 6: two of the four stairwell tiles.
    f.run(floor((0, 0), (20, 6), 1)).unwrap();
    let plan = f.run(stairs(5, 5, 0, 0)).unwrap();
    assert_eq!(plan.changes.len(), 3, "two cuts and the stairs");
    // A hole left open needs no cut at all.
    let plan = f.run(stairs(10, 7, 0, 0)).unwrap();
    assert_eq!(plan.changes.len(), 1);

    // Bulldozing leaves the hole, which can be floored again.
    let plan = f.run(remove_at(5, 6, 0)).unwrap();
    assert_eq!(plan.changes.len(), 1);
    assert!(!f.grid.has_floor(TilePos::new(5, 5, 1)));
    assert_eq!(f.run(floor((5, 5), (5, 8), 1)).unwrap().changes.len(), 4);
}

#[test]
fn every_stairs_refusal_has_its_reason() {
    use StairsRejection::*;
    let mut f = Fixture::new();
    slab(&mut f, 0, 2);
    assert_eq!(refusal(&f, stairs(8, 8, 1, 0)), NoLevelAbove);
    assert_eq!(refusal(&f, stairs(30, 60, 0, 0)), FootOutside);
    assert_eq!(refusal(&f, stairs(8, 0, 0, 0)), TopOutside);
    assert_eq!(refusal(&f, stairs(30, 30, 0, 0)), TopNoFloor);
    // The ordinary object rules come first.
    assert_eq!(
        f.plan(stairs(8, 62, 0, 0)),
        Err(BuildRejection::OutOfBounds)
    );
    f.run(walls((3, 10), (4, 10), 0)).unwrap();
    assert_eq!(
        f.plan(stairs(3, 8, 0, 0)),
        Err(BuildRejection::WallInTheWay)
    );

    // Stairs at (x, 8) facing +Z: tiles z = 8..=11, entry (x, 12, 0),
    // landing (x, 7, 1), stairwell (x, 8..=11, 1).
    f.run(place("cabinet", 6, 12, 0, 0)).unwrap();
    assert_eq!(
        refusal(&f, stairs(6, 8, 0, 0)),
        FootBlocked("cabinet".into())
    );
    f.run(place("rug", 7, 12, 0, 0)).unwrap();
    assert!(
        f.plan(stairs(7, 8, 0, 0)).is_ok(),
        "a rug does not block the foot"
    );
    f.run(walls((10, 12), (11, 12), 0)).unwrap();
    assert_eq!(refusal(&f, stairs(10, 8, 0, 0)), FootWall);
    f.run(place("cabinet", 12, 7, 1, 0)).unwrap();
    assert_eq!(
        refusal(&f, stairs(12, 8, 0, 0)),
        TopBlocked("cabinet".into())
    );
    f.run(walls((14, 8), (15, 8), 1)).unwrap();
    assert_eq!(refusal(&f, stairs(14, 8, 0, 0)), TopWall);
    f.run(place("cabinet", 16, 10, 1, 0)).unwrap();
    assert_eq!(
        refusal(&f, stairs(16, 8, 0, 0)),
        StairwellObject("cabinet".into())
    );
    f.run(walls((18, 10), (19, 10), 1)).unwrap();
    assert_eq!(refusal(&f, stairs(18, 8, 0, 0)), StairwellWall);

    // Stairs whose stairwell would swallow the landing of other stairs.
    f.run(stairs(4, 14, 0, 0)).unwrap(); // landing (4, 13, 1)
    assert_eq!(refusal(&f, stairs(1, 13, 0, 1)), StairwellCutsStairs);

    // Three levels: the foot of upper stairs needs floor, and the floor cut
    // for a stairwell must not hold up the level above.
    let mut f = Fixture::with_levels(3);
    slab(&mut f, 0, 3);
    assert_eq!(refusal(&f, stairs(8, 8, 0, 0)), StairwellHoldsFloor);
    f.run(remove_floor(9, 12, 2)).unwrap();
    f.run(remove_floor(9, 12, 1)).unwrap();
    assert_eq!(refusal(&f, stairs(9, 8, 1, 0)), FootNoFloor);
    assert!(f.plan(stairs(10, 8, 1, 0)).is_ok());

    // The messages say what is wrong.
    assert_eq!(
        BuildRejection::from(FootBlocked("Cabinet".into())).to_string(),
        "Cabinet blocks the foot of the stairs"
    );
    assert_eq!(BLOCKS.to_string(), "Would block the stairs");
}

#[test]
fn stairs_protect_their_ends_and_stairwell_until_bulldozed() {
    use StairsRejection::*;
    let mut f = Fixture::new();
    slab(&mut f, 2, 2);
    // Along the west edge of the slab: nothing upstairs west of the stairwell.
    let command = stairs(2, 8, 0, 0);
    let s = layout_of(&command);
    f.run(command).unwrap();
    let (entry, landing) = (s.entry, s.landing);

    // No floor back into the stairwell; the rest of a rectangle still builds.
    assert_eq!(
        f.plan(floor((2, 8), (2, 11), 1)),
        Err(BuildRejection::Stairs(Stairwell))
    );
    let plan = f.plan(floor((0, 8), (2, 11), 1));
    assert_eq!(
        plan,
        Err(BuildRejection::NeedsSupport),
        "nothing under x < 2"
    );
    // The landing keeps its floor.
    assert_eq!(
        f.plan(remove_floor(landing.x, landing.z, 1)),
        Err(BuildRejection::Stairs(ServesStairs))
    );
    // Walls across the foot, the top or the stairwell are refused...
    assert_eq!(f.plan(walls((2, 12), (3, 12), 0)), Err(BLOCKS));
    assert_eq!(f.plan(walls((2, 8), (3, 8), 1)), Err(BLOCKS));
    assert_eq!(f.plan(walls((2, 10), (3, 10), 1)), Err(BLOCKS));
    // ...but a long run across them builds the rest.
    let plan = f.plan(walls((0, 12), (6, 12), 0)).unwrap();
    assert_eq!(plan.changes.len(), 5);
    assert!(plan.is_skipped(Target::Edge(s.front_edge())));
    // Walls along the stairwell stand on it, even with no floor beyond.
    assert!(f.run(walls((2, 8), (2, 12), 1)).is_ok());
    assert!(f.run(walls((3, 8), (3, 12), 1)).is_ok());
    // Walls around the foot and the landing are fine if they leave a way in.
    assert!(f.run(walls((3, 12), (3, 14), 0)).is_ok());
    // Objects that block are refused on both ends; flat ones are fine.
    assert_eq!(
        f.plan(place("cabinet", entry.x, entry.z, 0, 0)),
        Err(BLOCKS)
    );
    assert_eq!(
        f.plan(place("cabinet", landing.x, landing.z, 1, 0)),
        Err(BLOCKS)
    );
    assert_eq!(f.plan(place("counter", 1, 12, 0, 0)), Err(BLOCKS), "2 wide");
    assert!(f.run(place("rug", entry.x, entry.z, 0, 0)).is_ok());

    // The west wall upstairs stands only on the stairwell, so the stairs stay.
    assert_eq!(
        f.plan(remove_at(2, 9, 0)),
        Err(BuildRejection::SupportsWall)
    );
    f.run(BuildCommand::RemoveWalls {
        run: WallRun::between(Vertex::new(2, 8, 1), Vertex::new(2, 12, 1)),
    })
    .unwrap();
    // The east wall has floor beyond it; bulldozing is fine now.
    let plan = f.run(remove_at(2, 9, 0)).unwrap();
    let BuildChange::DespawnObject { object, .. } = &plan.changes[0] else {
        panic!("expected a despawn");
    };
    assert_eq!(object.def, "stairs");

    // Everything the stairs held is free again.
    assert!(f.plan(floor((2, 8), (2, 11), 1)).is_ok());
    assert!(f.plan(remove_floor(landing.x, landing.z, 1)).is_ok());
    assert!(f.plan(walls((2, 12), (3, 12), 0)).is_ok());
    assert!(f.plan(place("cabinet", landing.x, landing.z, 1, 0)).is_ok());
    assert!(f.plan(place("counter", 1, 12, 0, 0)).is_ok());
    assert_eq!(
        f.plan(walls((2, 9), (3, 9), 1)),
        Err(BuildRejection::NeedsFloor),
        "no stairwell to stand on"
    );
}

/// The ghost and the server see the same rules: the server applies the cut
/// and refuses what would block the stairs.
#[test]
fn server_builds_stairs_through_the_hooks() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, net::NetPlugin::default(), BuildPlugin));
    app.insert_resource(data())
        .init_resource::<Grid>()
        .insert_resource(Site::from_map(&data().maps[0]));
    app.update();
    let send = |app: &mut App, message: BuildCommand| {
        app.world_mut().write_message(FromClient {
            client_id: ClientId::Server,
            message,
        });
    };
    send(&mut app, floor((0, 0), (20, 20), 0));
    send(&mut app, floor((0, 0), (20, 20), 1));
    let command = stairs(5, 5, 0, 1);
    let s = layout_of(&command);
    send(&mut app, command.clone());
    // In the same frame: the second command sees the stairs.
    send(&mut app, place("cabinet", s.entry.x, s.entry.z, 0, 0));
    send(&mut app, command.clone());
    app.update();

    let world = app.world_mut();
    let grid = world.resource::<Grid>();
    assert!(s.stairwell().all(|tile| !grid.has_floor(tile)));
    assert_eq!(grid.count(grid::Layer::Floor), 2 * 441 - 4);
    assert_eq!(world.resource::<ObjectIndex>().len(), 1);
    let rejections = world.resource::<Messages<ToClients<CommandRejected>>>();
    let reasons: Vec<_> = rejections
        .iter_current_update_messages()
        .map(|m| m.message.reason.clone())
        .collect();
    assert_eq!(reasons, ["Would block the stairs", "Overlaps stairs"]);

    // What the server refused, the ghost refuses through the same plan.
    let ctx = BuildContext::from_world(app.world()).unwrap();
    assert_eq!(
        plan(&ctx, &place("cabinet", s.entry.x, s.entry.z, 0, 0), None),
        Err(BLOCKS)
    );
    assert_eq!(
        plan(
            &ctx,
            &BuildCommand::PlaceFloor {
                rect: TileRect::single(s.front.with_level(1)),
                floor: CONCRETE,
            },
            None
        ),
        Err(BuildRejection::Stairs(StairsRejection::Stairwell))
    );
}

// ---------------------------------------------------------------------------
// Doorways

#[test]
fn doorways_go_on_bare_edges_or_replace_walls() {
    let mut f = Fixture::new();
    f.run(walls((0, 5), (6, 5), 0)).unwrap();
    let edge = TilePos::new(3, 5, 0).north_edge();
    // Over the wall: one change, at the doorway's own cost.
    let plan = f.run(doorway(edge)).unwrap();
    assert_eq!(plan.changes, [BuildChange::Wall { edge, wall: DOOR }]);
    assert_eq!(plan.cost, 60);
    assert_eq!(f.grid.wall(edge), DOOR);
    assert!(f.ctx().is_doorway(edge) && !f.ctx().has_solid_wall(edge));
    assert_eq!(f.plan(doorway(edge)), Err(BuildRejection::NothingToChange));
    // On a bare edge.
    let bare = TilePos::new(10, 10, 0).west_edge();
    assert!(f.run(doorway(bare)).is_ok());
    // And walled up again: a wall replaces it the same way.
    let plan = f.run(walls((3, 5), (4, 5), 0)).unwrap();
    assert_eq!(plan.changes, [BuildChange::Wall { edge, wall: PANEL }]);
    assert!(f.ctx().has_solid_wall(edge));
    // Bulldozing takes a doorway like any wall.
    let plan = f
        .run(BuildCommand::RemoveWalls {
            run: WallRun {
                start: bare.start(),
                axis: bare.axis,
                len: 1,
            },
        })
        .unwrap();
    assert_eq!(plan.changes.len(), 1);
    assert!(!f.grid.has_wall(bare));
}

#[test]
fn a_door_move_to_a_blocked_edge_leaves_both_edges_alone() {
    let mut f = Fixture::new();
    let from = TilePos::new(2, 2, 0).west_edge();
    let to = TilePos::new(8, 8, 0).west_edge();
    f.run(doorway(from)).unwrap();
    f.run(place("cabinet", 8, 8, 0, 0)).unwrap();
    assert!(matches!(f.run(BuildCommand::MoveDoor { from, to }),
        Err(BuildRejection::DoorwayBlocked(_))));
    assert_eq!(f.grid.wall(from), DOOR);
    assert_eq!(f.grid.wall(to), WallId::NONE);
}

#[test]
fn nothing_may_block_either_side_of_a_doorway() {
    let mut f = Fixture::new();
    // A doorway between (5, 5) and (5, 4).
    let edge = TilePos::new(5, 5, 0).north_edge();
    f.run(doorway(edge)).unwrap();
    for (x, z) in [(5, 5), (5, 4)] {
        assert_eq!(
            f.plan(place("cabinet", x, z, 0, 0)),
            Err(BuildRejection::BlocksDoorway),
            "({x}, {z})"
        );
    }
    // A 2x1 counter reaching either side is refused too; beside is fine.
    assert_eq!(
        f.plan(place("counter", 4, 5, 0, 0)),
        Err(BuildRejection::BlocksDoorway)
    );
    assert!(f.plan(place("counter", 6, 5, 0, 0)).is_ok());
    assert!(f.plan(place("cabinet", 4, 4, 0, 0)).is_ok(), "diagonally off");
    // Flat things can lie in the doorway.
    assert!(f.run(place("rug", 5, 5, 0, 0)).is_ok());
    assert_eq!(BuildRejection::BlocksDoorway.to_string(), "Would block a doorway");

    // A doorway cannot go where something already stands in the way.
    f.run(place("cabinet", 10, 10, 0, 0)).unwrap();
    for edge in TilePos::new(10, 10, 0).edges() {
        assert_eq!(
            f.plan(doorway(edge)),
            Err(BuildRejection::DoorwayBlocked("cabinet".into())),
            "{edge:?}"
        );
        assert!(f.plan(walls((edge.start().x, edge.start().z), (edge.end().x, edge.end().z), 0)).is_ok());
    }
    assert_eq!(
        BuildRejection::DoorwayBlocked("Cabinet".into()).to_string(),
        "Cabinet blocks the doorway"
    );
    // A run of doorways skips the blocked edge and builds the rest.
    let plan = f
        .plan(BuildCommand::PlaceWalls {
            run: WallRun::between(Vertex::new(8, 10, 0), Vertex::new(13, 10, 0)),
            wall: DOOR,
        })
        .unwrap();
    assert_eq!(plan.changes.len(), 4);
    assert!(plan.is_skipped(Target::Edge(TilePos::new(10, 10, 0).north_edge())));
}

#[test]
fn doorways_upstairs_need_floor_on_both_sides() {
    let mut f = Fixture::new();
    f.run(floor((0, 0), (10, 10), 0)).unwrap();
    f.run(floor((2, 2), (6, 6), 1)).unwrap();
    // On the edge of the upper floor: a wall is fine, a doorway into the
    // air is not.
    let rim = TilePos::new(4, 2, 1).north_edge();
    assert_eq!(f.plan(doorway(rim)), Err(BuildRejection::DoorwayNeedsFloor));
    assert!(f.plan(walls((4, 2), (5, 2), 1)).is_ok());
    // Inside it, fine.
    assert!(f.run(doorway(TilePos::new(4, 4, 1).north_edge())).is_ok());
    // The floor under a doorway stays, as under a wall.
    assert_eq!(
        f.plan(remove_floor(4, 4, 1)),
        Err(BuildRejection::SupportsWall)
    );
}

#[test]
fn doorways_may_stand_across_the_foot_and_top_of_stairs() {
    use StairsRejection::*;
    let mut f = Fixture::new();
    slab(&mut f, 0, 2);
    // Stairs at (4, 8) facing +Z: tiles z = 8..=11, entry (4, 12, 0),
    // landing (4, 7, 1), stairwell (4, 8..=11, 1).
    let command = stairs(4, 8, 0, 0);
    let s = layout_of(&command);
    f.run(command).unwrap();
    // Walls across the foot and top are refused; doorways are not.
    assert_eq!(f.plan(walls((4, 12), (5, 12), 0)), Err(BLOCKS));
    assert!(f.run(doorway(s.front_edge())).is_ok(), "a door at the foot");
    assert_eq!(f.plan(walls((4, 8), (5, 8), 1)), Err(BLOCKS));
    assert!(f.run(doorway(s.back_edge())).is_ok(), "a door at the top");
    // Across the stairwell, neither.
    let across = TilePos::new(4, 10, 1).north_edge();
    assert_eq!(f.plan(doorway(across)), Err(BLOCKS));
    // Beside the stairwell upstairs a wall stands on it, but a doorway
    // would open onto the hole.
    let side = TilePos::new(4, 9, 1).east_edge();
    assert!(f.plan(walls((5, 9), (5, 10), 1)).is_ok());
    assert_eq!(f.plan(doorway(side)), Err(BuildRejection::DoorwayNeedsFloor));
    // Beside the flight downstairs, the stairs block the doorway.
    assert_eq!(
        f.plan(doorway(TilePos::new(4, 9, 0).east_edge())),
        Err(BuildRejection::DoorwayBlocked("stairs".into()))
    );

    // Stairs placed where doorways already stand: across the foot and top
    // is fine, beside the flight or the stairwell is not.
    let mut f = Fixture::new();
    slab(&mut f, 0, 2);
    let t = |x, z, l| TilePos::new(x, z, l);
    f.run(doorway(t(10, 12, 0).north_edge())).unwrap(); // the foot of (10, 8)
    f.run(doorway(t(10, 8, 1).north_edge())).unwrap(); // the top of (10, 8)
    assert!(f.plan(stairs(10, 8, 0, 0)).is_ok());
    f.run(doorway(t(14, 9, 0).west_edge())).unwrap(); // beside a flight at (14, 8)
    assert_eq!(f.plan(stairs(14, 8, 0, 0)), Err(BuildRejection::BlocksDoorway));
    f.run(doorway(t(18, 9, 1).west_edge())).unwrap(); // beside a stairwell at (18, 8)
    assert_eq!(refusal(&f, stairs(18, 8, 0, 0)), StairwellDoorway);
    assert_eq!(
        BuildRejection::from(StairwellDoorway).to_string(),
        "A doorway upstairs would open onto the stairwell"
    );
}

// ---------------------------------------------------------------------------
// Wide stairs

fn wide(x: i32, z: i32, level: Level, turns: u8) -> BuildCommand {
    place("stairs_wide", x, z, level, turns)
}

#[test]
fn wide_stairs_cut_and_protect_both_columns() {
    for turns in 0..4 {
        let mut f = Fixture::new();
        slab(&mut f, 0, 2);
        let command = wide(8, 8, 0, turns);
        let plan = f.run(command).unwrap();
        let Some(BuildChange::SpawnObject(object)) = plan.changes.last() else {
            panic!("the stairs are spawned last");
        };
        let s = StairsLayout::of(object);
        assert_eq!(s.width, 2);
        let cut = plan.changes.len() - 1;
        assert_eq!(cut, 8, "both columns' stairwell: turns {turns}");
        for tile in s.stairwell() {
            assert!(!f.grid.has_floor(tile));
        }
        let ctx = f.ctx();
        for column in s.columns() {
            assert_eq!(ctx.stairs_ending_at(column.entry).len(), 1, "turns {turns}");
            assert_eq!(ctx.stairs_ending_at(column.landing).len(), 1);
            assert!(ctx.edge_blocks_stairs(column.front_edge()));
            assert!(ctx.edge_blocks_stairs(column.back_edge()));
            assert!(!ctx.wall_blocks_stairs(column.front_edge(), DOOR));
            assert_eq!(
                f.plan(place("cabinet", column.entry.x, column.entry.z, 0, 0)),
                Err(BLOCKS)
            );
            assert_eq!(
                f.plan(place("cabinet", column.landing.x, column.landing.z, 1, 0)),
                Err(BLOCKS)
            );
        }
        // No wall down the middle of the stairwell, between the columns.
        let (a, b) = (s.column(0).front.with_level(1), s.column(1).front.with_level(1));
        let middle = if a.x != b.x { a.east_edge() } else { a.south_edge() };
        assert!(ctx.crosses_stairwell(middle));
        // Walls along the long sides upstairs stand on the stairwell.
        for side in [protocol::build::StairsSide::Left, protocol::build::StairsSide::Right] {
            let up: Vec<Edge> = s.side_edges(side).filter(|e| e.level == 1).collect();
            for edge in up {
                assert!(check_wall_placement(&ctx, edge, PANEL).is_ok(), "{edge:?}");
            }
        }
    }
    // A second column's foot or top blocked refuses the whole flight.
    let mut f = Fixture::new();
    slab(&mut f, 0, 2);
    f.run(place("cabinet", 9, 12, 0, 0)).unwrap();
    assert_eq!(
        refusal(&f, wide(8, 8, 0, 0)),
        StairsRejection::FootBlocked("cabinet".into())
    );
    // Wide stairs at (12, 3) climb z = 6 to 3; column 1's top is the line
    // z = 3 at x = 13, upstairs.
    f.run(walls((13, 3), (14, 3), 1)).unwrap();
    assert_eq!(refusal(&f, wide(12, 3, 0, 0)), StairsRejection::TopWall);
}

#[test]
fn planned_stations_protect_the_staff_socket_and_its_wall_edges() {
    let mut f = Fixture::new();
    let root = content::find_assets_root().unwrap();
    f.data = content::load_game_data(&root).unwrap();
    f.metas = content::ModelMetas::load(&root, &f.data.objects);
    let origin = TilePos::new(20, 20, 0);
    for rotation in Rotation::ALL {
        for (id, staff_side) in [("service_counter", -1), ("noodle_counter", -1),
                                 ("grill_unit", 1), ("rock_oven", 1), ("deep_fryer", 1)] {
            let object = PlacedObject::new(f.data.object(id).unwrap(), origin, rotation, None);
            let step = rotation.facing() * staff_side;
            let mut plans = Blueprints::default();
            let blueprint = Entity::from_raw_u32(1).unwrap();
            plans.insert(blueprint, BlueprintWork::Object { object: object.clone(), cut: vec![] }, 0);
            for base in object.tiles() {
                let staff = base.offset(step.x, step.y);
                let edge = base.edges().into_iter().find(|edge| edge.tiles().contains(&staff)).unwrap();
                let ctx = BuildContext { plans: Some(&plans), ..f.ctx() };
                assert_eq!(check_wall_placement(&ctx, edge, PANEL), Err(BuildRejection::WallBlocksStaffPosition));
                let blocker = PlacedObject::new(f.data.object("trash_bin").unwrap(), staff, rotation, None);
                assert_eq!(check_object_placement(&ctx, &blocker), Err(BuildRejection::StaffSpaceBlocked));

                let mut walls = Blueprints::default();
                walls.insert(blueprint, BlueprintWork::Wall { edge, wall: PANEL }, 0);
                let ctx = BuildContext { plans: Some(&walls), ..f.ctx() };
                assert_eq!(check_object_placement(&ctx, &object), Err(BuildRejection::WallBlocksStaffPosition));
                assert!(check_object_placement(&f.ctx(), &object).is_ok());
            }
        }
    }
}
