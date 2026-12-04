//! Drives the gesture systems with synthetic input, no window needed.

use super::*;
use bevy::ecs::message::Messages;
use protocol::coords::{CHUNK_AREA, EdgeAxis};
use protocol::rooms::{Room, RoomCommand, RoomId, RoomShape, RoomStats, Side};
use rooms::{RoomChunk, RoomMap, Rooms};

fn app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    let root = content::find_assets_root().expect("assets folder");
    let data = content::load_game_data(&root).expect("data");
    app.insert_resource(Site::from_map(&data.maps[0]))
        .insert_resource(data)
        .init_resource::<Grid>()
        .init_resource::<ObjectIndex>()
        .init_resource::<build::Blueprints>()
        .init_resource::<ModelMetas>()
        .init_resource::<CursorOnPlane>()
        .init_resource::<PointerOverUi>()
        .init_resource::<view::WallDisplay>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ActiveTool>()
        .init_resource::<Selection>()
        .init_resource::<queue_tool::Stroke>()
        .add_message::<protocol::peons::QueuePaint>()
        .init_resource::<Gesture>()
        .init_resource::<Preview>()
        .init_resource::<RoomMap>()
        .init_resource::<Rooms>()
        .init_resource::<RoomTool>()
        .init_resource::<RoomPreview>()
        .init_resource::<room_tool::PendingRooms>()
        .add_message::<BuildCommand>()
        .add_message::<RoomCommand>()
        .add_message::<WorldRightClick>()
        .add_systems(Startup, default_selections)
        .add_systems(
            Update,
            (
                room_tool::default_room_kind,
                tool_hotkeys,
                update_gesture,
                queue_tool::paint,
                room_tool::update_room_gesture,
                room_tool::send_pending_rooms,
                selection::click_to_select,
                selection::drop_stale_selection,
                (validate_preview, confirm_move).chain(),
            )
                .chain(),
        );
    app.update();
    app
}

enum Mouse {
    Press,
    Hold,
    Release,
}

/// Runs one frame with the cursor at `(x, z)` on level 0 and returns what was sent.
/// The cursor ray comes down steeply from the camera's side, as in the game.
fn frame(app: &mut App, x: f32, z: f32, mouse: Mouse) -> Vec<BuildCommand> {
    let point = Vec3::new(x, 0.0, z);
    let eye = point + Vec3::new(20.0, 30.0, 20.0);
    {
        let mut cursor = app.world_mut().resource_mut::<CursorOnPlane>();
        cursor.point = Some(point);
        cursor.ray = Some(Ray3d::new(eye, Dir3::new(point - eye).unwrap()));
    }
    {
        let mut buttons = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        match mouse {
            Mouse::Press => buttons.press(MouseButton::Left),
            Mouse::Hold => {}
            Mouse::Release => buttons.release(MouseButton::Left),
        }
    }
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .clear();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear();
    app.world_mut()
        .resource_mut::<Messages<BuildCommand>>()
        .drain()
        .collect()
}

fn select(app: &mut App, tool: Tool) {
    app.world_mut().resource_mut::<ActiveTool>().tool = tool;
}

#[test]
fn floor_drag_sends_a_rectangle() {
    let mut app = app();
    select(&mut app, Tool::Floor);
    assert!(frame(&mut app, 10.5, 10.5, Mouse::Press).is_empty());
    assert!(frame(&mut app, 12.5, 11.5, Mouse::Hold).is_empty());
    // While dragging, the ghost is validated: six tiles to build.
    let preview = app.world().resource::<Preview>();
    let plan = preview.result.clone().unwrap().unwrap();
    assert_eq!(plan.changes.len(), 6);
    let sent = frame(&mut app, 12.5, 11.5, Mouse::Release);
    let rect = TileRect::from_corners(TilePos::new(10, 10, 0), TilePos::new(12, 11, 0));
    assert_eq!(
        sent,
        [BuildCommand::PlaceFloor {
            rect,
            floor: FloorId(1)
        }]
    );
}

#[test]
fn wall_drag_snaps_to_corners_and_one_axis() {
    let mut app = app();
    select(&mut app, Tool::Wall);
    frame(&mut app, 20.1, 20.2, Mouse::Press);
    let sent = frame(&mut app, 24.4, 20.9, Mouse::Release);
    let [BuildCommand::PlaceWalls { run, wall }] = sent.as_slice() else {
        panic!("expected one wall run, got {sent:?}");
    };
    assert_eq!(*wall, WallId(1));
    assert_eq!(run.start, Vertex::new(20, 20, 0));
    assert_eq!((run.axis, run.len), (EdgeAxis::X, 4));
}

#[test]
fn a_room_door_click_replaces_the_wall_under_the_cursor() {
    let mut app = app();
    let area = rect(30, 30, 32, 32);
    mirror_room(&mut app, 1, "restroom", area);
    room_tool(&mut app, "restroom");
    app.world_mut().resource_mut::<RoomTool>().mode = RoomMode::Door;
    let edge = TilePos::new(31, 32, 0).south_edge();
    let neighbor = TilePos::new(32, 32, 0).south_edge();
    {
        let mut grid = app.world_mut().resource_mut::<Grid>();
        grid.set_wall(edge, WallId(2));
        grid.set_wall(neighbor, WallId(2));
    }
    // The cursor ray reaches this face well above the floor behind it.
    let (sent, rooms) = drag(&mut app, (30.2, 31.7), (30.2, 31.7));
    assert!(rooms.is_empty());
    assert_eq!(app.world().resource::<RoomPreview>().rect, None);
    apply_click(&mut app, &sent);
    let grid = app.world().resource::<Grid>();
    assert_eq!(grid.wall(edge), WallId::DOORWAY);
    assert_eq!(grid.wall(neighbor), WallId(2));
    right_click(&mut app);
    frame(&mut app, 30.2, 31.7, Mouse::Hold);
    assert_eq!(app.world().resource::<RoomTool>().mode, RoomMode::Designate);
    assert_eq!(app.world().resource::<ActiveTool>().tool, Tool::Select);
    assert!(app.world().resource::<Preview>().command.is_none());
}

#[test]
fn room_door_tool_targets_the_face_of_a_ghost_wall() {
    let mut app = app();
    room_tool(&mut app, "restroom");
    app.world_mut().resource_mut::<RoomTool>().mode = RoomMode::Door;
    let edge = TilePos::new(31, 32, 0).south_edge();
    let entity = app.world_mut().spawn_empty().id();
    let work = protocol::build::BlueprintWork::Wall { edge, wall: WallId(1) };
    app.world_mut().resource_mut::<Blueprints>().insert(entity, work, 40);
    let at = (30.2, 31.7);
    frame(&mut app, at.0, at.1, Mouse::Press);
    let preview = app.world().resource::<Preview>();
    assert!(matches!(&preview.result, Some(Ok(_))));
    assert_eq!(frame(&mut app, at.0, at.1, Mouse::Release), [BuildCommand::PlaceWalls {
        run: WallRun::between(edge.start(), edge.end()),
        wall: WallId::DOORWAY,
    }]);
}

#[test]
fn choosing_a_room_door_waits_for_a_type_then_places_that_type() {
    let mut app = app();
    room_tool(&mut app, "restroom");
    app.world_mut().resource_mut::<RoomTool>().mode = RoomMode::ChooseDoor;
    let at = (10.96, 10.4);
    let (build, rooms) = drag(&mut app, at, at);
    assert!(build.is_empty() && rooms.is_empty());

    let data = app.world().resource::<GameData>();
    let frame = data.wall_ids().find(|&id| data.wall(id).unwrap().id == "open_doorframe").unwrap();
    {
        let mut tool = app.world_mut().resource_mut::<RoomTool>();
        tool.door = frame;
        tool.mode = RoomMode::Door;
    }
    let (build, rooms) = drag(&mut app, at, at);
    assert!(rooms.is_empty());
    apply_click(&mut app, &build);
    assert_eq!(app.world().resource::<Grid>().wall(TilePos::new(10, 10, 0).east_edge()), frame);
}

#[test]
fn a_door_from_the_wall_palette_snaps_to_an_empty_grid_edge() {
    let mut app = app();
    select(&mut app, Tool::Wall);
    app.world_mut().resource_mut::<ActiveTool>().wall = WallId::DOORWAY;
    let (sent, _) = drag(&mut app, (10.96, 10.4), (10.96, 10.4));
    apply_click(&mut app, &sent);
    let edge = TilePos::new(10, 10, 0).east_edge();
    assert_eq!(app.world().resource::<Grid>().wall(edge), WallId::DOORWAY);
}

#[test]
fn door_tool_drags_a_single_hatch_and_removes_it_with_a_modifier() {
    let mut app = app();
    select(&mut app, Tool::Wall);
    app.world_mut().resource_mut::<ActiveTool>().wall = WallId::DOORWAY;
    let from = TilePos::new(10, 10, 0).east_edge();
    let to = TilePos::new(15, 14, 0).south_edge();
    app.world_mut().resource_mut::<Grid>().set_wall(from, WallId::DOORWAY);
    let (sent, _) = drag(&mut app, (10.96, 10.4), (15.5, 14.96));
    assert_eq!(sent, [BuildCommand::MoveDoor { from, to }]);
    apply_click(&mut app, &sent);
    assert_eq!(app.world().resource::<Grid>().wall(from), WallId::NONE);
    assert_eq!(app.world().resource::<Grid>().wall(to), WallId::DOORWAY);
    app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::ControlLeft);
    let (sent, _) = drag(&mut app, (15.5, 14.96), (15.5, 14.96));
    apply_click(&mut app, &sent);
    assert_eq!(app.world().resource::<Grid>().wall(to), WallId::NONE);
}

#[test]
fn object_click_places_rotated_and_centred() {
    let mut app = app();
    select(&mut app, Tool::Object);
    app.world_mut().resource_mut::<ActiveTool>().object = Some("food_cabinet".into());
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyR);
    frame(&mut app, 30.5, 30.5, Mouse::Hold);
    assert_eq!(
        app.world().resource::<ActiveTool>().rotation,
        Rotation::quarter_turns(1)
    );
    let sent = frame(&mut app, 30.5, 30.5, Mouse::Press);
    assert_eq!(
        sent,
        [BuildCommand::PlaceObject {
            def: "food_cabinet".into(),
            origin: TilePos::new(30, 30, 0),
            rotation: Rotation::quarter_turns(1),
        }]
    );
}

/// A right click in the world: a press, then a release with no pan.
fn right_click(app: &mut App) {
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Right);
    app.update();
    {
        let mut buttons = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        buttons.release(MouseButton::Right);
        buttons.clear();
    }
    app.world_mut().write_message(WorldRightClick);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .clear();
}

#[test]
fn a_right_click_puts_the_held_object_away_but_keeps_the_object_list() {
    let mut app = app();
    let cabinet = spawn_box(&mut app, 32, 30, view::PickKind::Object, 2.0);
    select(&mut app, Tool::Object);
    frame(&mut app, 30.5, 30.5, Mouse::Hold);
    assert!(matches!(
        app.world().resource::<Preview>().command,
        Some(BuildCommand::PlaceObject { .. })
    ));

    right_click(&mut app);
    assert!(frame(&mut app, 30.5, 30.5, Mouse::Hold).is_empty());
    assert_eq!(app.world().resource::<ActiveTool>().tool, Tool::Object);
    assert!(app.world().resource::<ActiveTool>().object.is_none());
    right_click(&mut app);
    assert_eq!(app.world().resource::<ActiveTool>().tool, Tool::Object);
    assert!(app.world().resource::<Preview>().command.is_none());
    assert!(frame(&mut app, 32.5, 30.5, Mouse::Press).is_empty());
    assert_eq!(selected(&app), Some(cabinet));
}

#[test]
fn a_right_click_drops_a_drag_before_the_tool() {
    let mut app = app();
    select(&mut app, Tool::Floor);
    frame(&mut app, 10.5, 10.5, Mouse::Press);
    frame(&mut app, 12.5, 11.5, Mouse::Hold);
    right_click(&mut app);
    assert_eq!(*app.world().resource::<Gesture>(), Gesture::Idle);
    assert_eq!(app.world().resource::<ActiveTool>().tool, Tool::Floor);
    assert!(frame(&mut app, 12.5, 11.5, Mouse::Release).is_empty());
    right_click(&mut app);
    assert_eq!(app.world().resource::<ActiveTool>().tool, Tool::Select);
}

#[test]
fn a_right_click_preserves_the_selection_and_cancels_the_tool() {
    let mut app = app();
    let cabinet = spawn_box(&mut app, 40, 40, view::PickKind::Object, 2.0);
    frame(&mut app, 40.5, 40.5, Mouse::Press);
    frame(&mut app, 40.5, 40.5, Mouse::Release);
    assert_eq!(selected(&app), Some(cabinet));
    right_click(&mut app);
    assert_eq!(selected(&app), Some(cabinet));
    select(&mut app, Tool::Bulldoze);
    right_click(&mut app);
    assert_eq!(app.world().resource::<ActiveTool>().tool, Tool::Select);
}

#[test]
fn clicks_on_the_ui_do_not_build() {
    let mut app = app();
    select(&mut app, Tool::Object);
    app.world_mut().resource_mut::<PointerOverUi>().0 = true;
    assert!(frame(&mut app, 30.5, 30.5, Mouse::Press).is_empty());
}

#[test]
fn bulldoze_click_removes_floor_under_the_cursor() {
    let mut app = app();
    select(&mut app, Tool::Bulldoze);
    frame(&mut app, 5.5, 6.5, Mouse::Press);
    let sent = frame(&mut app, 5.5, 6.5, Mouse::Release);
    assert_eq!(
        sent,
        [BuildCommand::RemoveFloor {
            rect: TileRect::single(TilePos::new(5, 6, 0))
        }]
    );
}

/// Apply the tool's emitted command with the same validation and world changes as the server.
fn apply_click(app: &mut App, sent: &[BuildCommand]) {
    let [command] = sent else {
        panic!("expected one build command, got {sent:?}")
    };
    let plan = build::plan(
        &BuildContext::from_world(app.world()).unwrap(),
        command,
        None,
    )
    .unwrap();
    build::apply_plan(app.world_mut(), &plan);
}

#[test]
fn bulldoze_hits_the_wall_face_then_the_cabinet_behind_it() {
    let mut app = app();
    select(&mut app, Tool::Bulldoze);
    let floor = TilePos::new(30, 30, 0);
    lay_floor(&mut app, TileRect::single(floor));
    let origin = floor.offset(1, 1);
    let cabinet = spawn_box(&mut app, origin.x, origin.z, view::PickKind::Object, 2.0);
    let object = protocol::build::PlacedObject {
        def: "drink_cabinet".into(),
        origin,
        rotation: Rotation::default(),
        size: protocol::defs::Footprint::new(1, 1),
        layer: protocol::defs::ObjectLayer::Standard,
        owner: None,
    };
    app.world_mut()
        .entity_mut(cabinet)
        .insert((object.clone(), Visibility::Visible));
    app.world_mut()
        .resource_mut::<ObjectIndex>()
        .insert(cabinet, object);

    let wall = origin.south_edge();
    app.world_mut()
        .resource_mut::<Grid>()
        .set_wall(wall, WallId(1));
    let next_segment = origin.offset(1, 0).south_edge();
    app.world_mut()
        .resource_mut::<Grid>()
        .set_wall(next_segment, WallId(1));
    // The ray hits the wall high on its face, then the cabinet, then the floor.
    // Aim slightly left of the shared wall post.
    frame(&mut app, 30.3, 30.5, Mouse::Press);
    let preview = app.world().resource::<Preview>().command.clone().unwrap();
    let sent = frame(&mut app, 30.3, 30.5, Mouse::Release);
    assert_eq!(sent, [preview]);
    apply_click(&mut app, &sent);
    assert!(!app.world().resource::<Grid>().has_wall(wall));
    assert!(app.world().resource::<Grid>().has_wall(next_segment));
    assert!(
        app.world()
            .get::<protocol::build::PlacedObject>(cabinet)
            .is_some()
    );

    frame(&mut app, 30.3, 30.5, Mouse::Press);
    let sent = frame(&mut app, 30.3, 30.5, Mouse::Release);
    apply_click(&mut app, &sent);
    assert!(
        app.world()
            .get::<protocol::build::PlacedObject>(cabinet)
            .is_none()
    );
    assert!(app.world().resource::<Grid>().has_floor(floor));
}

#[test]
fn bulldoze_drag_removes_the_doorway_and_wall_in_low_wall_view() {
    let mut app = app();
    select(&mut app, Tool::Bulldoze);
    app.world_mut().resource_mut::<view::WallDisplay>().low = true;
    let tile = TilePos::new(20, 20, 0);
    let doorway = tile.west_edge();
    let wall = tile.offset(0, 1).west_edge();
    let side = tile.north_edge();
    {
        let mut grid = app.world_mut().resource_mut::<Grid>();
        grid.set_wall(doorway, WallId::DOORWAY);
        grid.set_wall(wall, WallId(1));
        grid.set_wall(side, WallId(1));
    }
    lay_floor(&mut app, TileRect::single(tile));
    // The floor point is behind the wall. Above the lowered top it should pick floor.
    frame(&mut app, 19.3, 20.0, Mouse::Hold);
    assert!(matches!(
        app.world().resource::<Preview>().command,
        Some(BuildCommand::RemoveFloor { .. })
    ));
    frame(&mut app, 19.85, 20.35, Mouse::Press);
    let sent = frame(&mut app, 19.85, 20.35, Mouse::Release);
    apply_click(&mut app, &sent);
    let grid = app.world().resource::<Grid>();
    assert!(!grid.has_wall(doorway));
    assert!(grid.has_wall(wall) && grid.has_wall(side) && grid.has_floor(tile));

    // Drag back along the same wall, ending on the doorway.
    app.world_mut().resource_mut::<Grid>().set_wall(doorway, WallId::DOORWAY);
    frame(&mut app, 19.85, 21.35, Mouse::Press);
    let sent = frame(&mut app, 19.85, 20.35, Mouse::Release);
    apply_click(&mut app, &sent);
    let grid = app.world().resource::<Grid>();
    assert!(!grid.has_wall(doorway) && !grid.has_wall(wall));
    assert!(grid.has_wall(side) && grid.has_floor(tile));
}

#[test]
fn a_wall_drag_cannot_demolish_the_floor_when_released_off_the_wall() {
    let mut app = app();
    select(&mut app, Tool::Bulldoze);
    let wall = TilePos::new(12, 12, 0).north_edge();
    app.world_mut()
        .resource_mut::<Grid>()
        .set_wall(wall, WallId(1));
    lay_floor(&mut app, rect(10, 10, 15, 15));

    frame(&mut app, 12.4, 11.9, Mouse::Press);
    assert!(matches!(
        app.world().resource::<Preview>().command,
        Some(BuildCommand::RemoveWalls { .. })
    ));
    assert!(frame(&mut app, 15.5, 15.5, Mouse::Release).is_empty());

    frame(&mut app, 15.5, 15.5, Mouse::Press);
    let sent = frame(&mut app, 14.5, 14.5, Mouse::Release);
    assert_eq!(
        sent,
        [BuildCommand::RemoveFloor {
            rect: rect(14, 14, 15, 15)
        }]
    );
    apply_click(&mut app, &sent);
    let grid = app.world().resource::<Grid>();
    assert!(grid.has_wall(wall));
    assert!(!grid.has_floor(TilePos::new(14, 14, 0)));
}

fn press_key(app: &mut App, key: KeyCode) {
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(key);
    app.update();
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.release(key);
    keys.clear();
}

fn selected(app: &App) -> Option<Entity> {
    app.world().resource::<Selection>().entity
}

/// A cabinet-sized box standing on tile (x, z).
fn spawn_box(app: &mut App, x: i32, z: i32, kind: view::PickKind, height: f32) -> Entity {
    let half = if kind == view::PickKind::Peon {
        0.35
    } else {
        0.45
    };
    app.world_mut()
        .spawn((
            Transform::from_xyz(x as f32 + 0.5, 0.0, z as f32 + 0.5),
            view::Pickable3d::new(
                Vec3::new(-half, 0.0, -half),
                Vec3::new(half, height, half),
                kind,
            ),
        ))
        .id()
}

#[test]
fn select_tool_picks_what_is_under_the_cursor() {
    let mut app = app();
    let cabinet = spawn_box(&mut app, 40, 40, view::PickKind::Object, 2.0);
    frame(&mut app, 40.5, 40.5, Mouse::Press);
    frame(&mut app, 40.5, 40.5, Mouse::Release);
    assert_eq!(selected(&app), Some(cabinet));
    // Empty ground clears it.
    frame(&mut app, 60.5, 60.5, Mouse::Press);
    frame(&mut app, 60.5, 60.5, Mouse::Release);
    assert_eq!(selected(&app), None);
}

#[test]
fn a_peon_in_front_wins_over_the_cabinet_behind_it() {
    let mut app = app();
    let _cabinet = spawn_box(&mut app, 40, 40, view::PickKind::Object, 2.0);
    // The camera looks from +X+Z, so the peon one tile that way is in front.
    let peon = spawn_box(&mut app, 41, 41, view::PickKind::Peon, 1.6);
    frame(&mut app, 41.5, 41.5, Mouse::Press);
    assert_eq!(selected(&app), Some(peon));
}

#[test]
fn hidden_things_cannot_be_picked() {
    let mut app = app();
    let ship = spawn_box(&mut app, 40, 40, view::PickKind::Ship, 3.0);
    app.world_mut()
        .get_mut::<view::Pickable3d>(ship)
        .unwrap()
        .enabled = false;
    frame(&mut app, 40.5, 40.5, Mouse::Press);
    assert_eq!(selected(&app), None);
}

#[test]
fn clicks_only_select_with_the_select_tool() {
    let mut app = app();
    spawn_box(&mut app, 40, 40, view::PickKind::Object, 2.0);
    select(&mut app, Tool::Floor);
    frame(&mut app, 40.5, 40.5, Mouse::Press);
    frame(&mut app, 40.5, 40.5, Mouse::Release);
    assert_eq!(selected(&app), None);
}

#[test]
fn escape_closes_the_selection_first_then_the_tool() {
    let mut app = app();
    let cabinet = spawn_box(&mut app, 40, 40, view::PickKind::Object, 2.0);
    frame(&mut app, 40.5, 40.5, Mouse::Press);
    assert_eq!(selected(&app), Some(cabinet));
    press_key(&mut app, KeyCode::Escape);
    assert_eq!(selected(&app), None);
    select(&mut app, Tool::Wall);
    press_key(&mut app, KeyCode::Escape);
    assert_eq!(app.world().resource::<ActiveTool>().tool, Tool::Select);
}

#[test]
fn a_selection_that_goes_away_is_dropped() {
    let mut app = app();
    let cabinet = spawn_box(&mut app, 40, 40, view::PickKind::Object, 2.0);
    frame(&mut app, 40.5, 40.5, Mouse::Press);
    assert_eq!(selected(&app), Some(cabinet));
    app.world_mut().despawn(cabinet);
    app.update();
    assert_eq!(selected(&app), None);
}

// ---------------------------------------------------------------------------
// The room tool.

fn rooms_sent(app: &mut App) -> Vec<RoomCommand> {
    app.world_mut()
        .resource_mut::<Messages<RoomCommand>>()
        .drain()
        .collect()
}

fn rect(x0: i32, z0: i32, x1: i32, z1: i32) -> TileRect {
    TileRect::from_corners(TilePos::new(x0, z0, 0), TilePos::new(x1, z1, 0))
}

fn lay_floor(app: &mut App, area: TileRect) {
    let mut grid = app.world_mut().resource_mut::<Grid>();
    for tile in area.tiles() {
        grid.set_floor(tile, FloorId(1));
    }
}

/// A room as a client mirrors it: its tiles in the room map and its
/// replicated components on an entity.
fn mirror_room(app: &mut App, id: u32, kind: &str, area: TileRect) -> Entity {
    lay_floor(app, area);
    {
        let mut map = app.world_mut().resource_mut::<RoomMap>();
        let mut chunks: std::collections::HashMap<protocol::coords::ChunkKey, Box<[RoomId; CHUNK_AREA]>> =
            std::collections::HashMap::new();
        for (key, chunk) in map.chunks() {
            chunks.insert(key, Box::new(*chunk.tiles()));
        }
        for tile in area.tiles() {
            chunks
                .entry(tile.chunk())
                .or_insert_with(|| Box::new([RoomId::NONE; CHUNK_AREA]))[tile.local_index()] =
                RoomId(id);
        }
        for (key, tiles) in chunks {
            map.insert_chunk(key, RoomChunk::from_tiles(tiles));
        }
    }
    app.world_mut()
        .spawn((
            Room {
                id: RoomId(id),
                kind: kind.into(),
                name: format!("Room {id}"),
                owner: None,
                level: 0,
            },
            RoomShape {
                tiles: area.area() as u32,
                bounds: area,
            },
            RoomStats {
                area: area.area() as u32,
                widest: area.width().min(area.depth()) as u8,
                ..default()
            },
        ))
        .id()
}

fn room_tool(app: &mut App, kind: &str) {
    select(app, Tool::Rooms);
    app.world_mut().resource_mut::<RoomTool>().kind = Some(kind.into());
}

fn drag(app: &mut App, from: (f32, f32), to: (f32, f32)) -> (Vec<BuildCommand>, Vec<RoomCommand>) {
    let mut built = frame(app, from.0, from.1, Mouse::Press);
    built.extend(frame(app, to.0, to.1, Mouse::Hold));
    built.extend(frame(app, to.0, to.1, Mouse::Release));
    (built, rooms_sent(app))
}

#[test]
fn dragging_designates_a_room_judged_like_the_server() {
    let mut app = app();
    room_tool(&mut app, "snack_bar");
    lay_floor(&mut app, rect(10, 10, 13, 12));
    frame(&mut app, 10.5, 10.5, Mouse::Press);
    frame(&mut app, 13.5, 12.5, Mouse::Hold);
    {
        let preview = app.world().resource::<RoomPreview>();
        assert!(preview.dragging);
        assert_eq!(preview.error, None);
        // Twelve tiles at the snack bar's 10 a tile.
        assert_eq!(preview.changed, 12);
        assert_eq!(preview.cost, 120);
        assert_eq!(preview.label, "Snack Shack");
    }
    let sent = frame(&mut app, 13.5, 12.5, Mouse::Release);
    assert!(sent.is_empty(), "no build commands: {sent:?}");
    assert_eq!(
        rooms_sent(&mut app),
        [RoomCommand::Designate {
            rect: rect(10, 10, 13, 12),
            kind: "snack_bar".into(),
            name: None,
        }]
    );
}

#[test]
fn bare_ground_and_overlaps_are_refused_with_the_reason() {
    let mut app = app();
    room_tool(&mut app, "shop");
    frame(&mut app, 30.5, 30.5, Mouse::Press);
    frame(&mut app, 32.5, 31.5, Mouse::Hold);
    let error = app.world().resource::<RoomPreview>().error.clone();
    assert_eq!(error.as_deref(), Some("Needs floor first: 6 tiles are bare"));
    frame(&mut app, 32.5, 31.5, Mouse::Release);
    assert!(rooms_sent(&mut app).is_empty());
    // Over another room: named.
    mirror_room(&mut app, 4, "diner", rect(40, 40, 44, 44));
    lay_floor(&mut app, rect(38, 40, 39, 44));
    frame(&mut app, 38.5, 40.5, Mouse::Press);
    frame(&mut app, 41.5, 42.5, Mouse::Hold);
    let error = app.world().resource::<RoomPreview>().error.clone();
    assert_eq!(error.as_deref(), Some("Overlaps Room 4"));
}

#[test]
fn a_small_room_is_allowed_but_warned() {
    let mut app = app();
    room_tool(&mut app, "diner");
    lay_floor(&mut app, rect(10, 10, 11, 11));
    frame(&mut app, 10.5, 10.5, Mouse::Press);
    frame(&mut app, 11.5, 11.5, Mouse::Hold);
    let preview = app.world().resource::<RoomPreview>().clone();
    assert_eq!(preview.error, None);
    assert!(
        preview.warnings[0].starts_with("Too small to work: 4 tiles"),
        "{:?}",
        preview.warnings
    );
    frame(&mut app, 11.5, 11.5, Mouse::Release);
    assert_eq!(rooms_sent(&mut app).len(), 1);
}

#[test]
fn dragging_from_inside_a_room_of_the_same_type_extends_it() {
    let mut app = app();
    mirror_room(&mut app, 1, "snack_bar", rect(10, 10, 12, 11));
    lay_floor(&mut app, rect(13, 10, 14, 11));
    room_tool(&mut app, "snack_bar");
    let (_, sent) = drag(&mut app, (11.5, 11.5), (14.5, 11.5));
    assert_eq!(
        sent,
        [RoomCommand::Extend {
            room: RoomId(1),
            rect: rect(11, 11, 14, 11),
        }]
    );
    // From inside a room of another type it is a new room, and overlaps.
    room_tool(&mut app, "shop");
    let (_, sent) = drag(&mut app, (11.5, 11.5), (14.5, 11.5));
    assert!(sent.is_empty());
}

#[test]
fn shrinking_takes_tiles_out_with_a_modifier_or_the_sub_tool() {
    let mut app = app();
    mirror_room(&mut app, 1, "lounge", rect(10, 10, 13, 12));
    room_tool(&mut app, "lounge");
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ControlLeft);
    frame(&mut app, 13.5, 10.5, Mouse::Press);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ControlLeft);
    frame(&mut app, 13.5, 12.5, Mouse::Hold);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ControlLeft);
    frame(&mut app, 13.5, 12.5, Mouse::Release);
    assert_eq!(
        rooms_sent(&mut app),
        [RoomCommand::Shrink {
            room: RoomId(1),
            rect: rect(13, 10, 13, 12),
        }]
    );
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .release(KeyCode::ControlLeft);
    // The Shrink sub-tool does the same without a key, and refuses a cut
    // through the middle.
    app.world_mut().resource_mut::<RoomTool>().mode = RoomMode::Shrink;
    frame(&mut app, 11.5, 10.5, Mouse::Press);
    frame(&mut app, 11.5, 12.5, Mouse::Hold);
    let error = app.world().resource::<RoomPreview>().error.clone();
    assert_eq!(error.as_deref(), Some("That would split Room 1 in two"));
    frame(&mut app, 11.5, 12.5, Mouse::Release);
    assert!(rooms_sent(&mut app).is_empty());
    let (_, sent) = drag(&mut app, (10.5, 12.5), (13.5, 12.5));
    assert_eq!(
        sent,
        [RoomCommand::Shrink {
            room: RoomId(1),
            rect: rect(10, 12, 13, 12),
        }]
    );
}

#[test]
fn a_bay_sends_floor_then_walls_then_the_room() {
    let mut app = app();
    room_tool(&mut app, "diner");
    {
        let mut tool = app.world_mut().resource_mut::<RoomTool>();
        tool.bay = true;
        tool.front = Side::South;
    }
    frame(&mut app, 20.5, 20.5, Mouse::Press);
    frame(&mut app, 24.5, 23.5, Mouse::Hold);
    {
        let preview = app.world().resource::<RoomPreview>();
        assert_eq!(preview.error, None);
        // 20 tiles of concrete at 10, 5 + 4 + 4 edges of corrugated at 40,
        // 20 tiles of diner at 25.
        assert_eq!(
            preview.parts,
            vec![("Floor", 200), ("Walls", 13 * 40), ("Room", 500)]
        );
        assert_eq!(preview.cost, 200 + 520 + 500);
    }
    let built = frame(&mut app, 24.5, 23.5, Mouse::Release);
    let area = rect(20, 20, 24, 23);
    assert_eq!(
        built[0],
        BuildCommand::PlaceFloor {
            rect: area,
            floor: FloorId(1)
        }
    );
    let walls: Vec<_> = built[1..]
        .iter()
        .map(|c| match c {
            BuildCommand::PlaceWalls { run, .. } => (run.axis, run.len),
            other => panic!("expected walls, got {other:?}"),
        })
        .collect();
    assert_eq!(walls.len(), 3, "the south front stays open");
    assert!(walls.contains(&(EdgeAxis::X, 5)));
    // The room waits for its floor.
    assert!(rooms_sent(&mut app).is_empty());
    frame(&mut app, 24.5, 23.5, Mouse::Hold);
    assert!(rooms_sent(&mut app).is_empty());
    lay_floor(&mut app, area);
    frame(&mut app, 24.5, 23.5, Mouse::Hold);
    assert_eq!(
        rooms_sent(&mut app),
        [RoomCommand::Designate {
            rect: area,
            kind: "diner".into(),
            name: None,
        }]
    );
}

#[test]
fn an_enclosed_bay_gets_a_doorway_in_its_front() {
    let mut app = app();
    room_tool(&mut app, "restroom");
    {
        let mut tool = app.world_mut().resource_mut::<RoomTool>();
        tool.bay = true;
        tool.front = Side::East;
    }
    // A doorway last selected in the Walls palette must not line the whole bay.
    app.world_mut().resource_mut::<ActiveTool>().wall = WallId::DOORWAY;
    let (built, _) = drag(&mut app, (50.5, 50.5), (52.5, 52.5));
    let preview = app.world().resource::<RoomPreview>();
    assert_eq!(preview.walls.len(), 12);
    assert!(preview.parts.contains(&("Walls", 11 * 40 + 60)));
    let area = rect(50, 50, 52, 52);
    let door = TilePos::new(52, 51, 0).east_edge();
    for command in &built {
        apply_click(&mut app, std::slice::from_ref(command));
    }
    let grid = app.world().resource::<Grid>();
    for edge in Side::ALL.into_iter().flat_map(|side| side.run_of(area).edges()) {
        assert_eq!(grid.wall(edge), if edge == door { WallId::DOORWAY } else { WallId(1) });
    }
}

#[test]
fn an_upper_bay_uses_its_new_floor_and_requires_a_landing_outside_its_door() {
    let mut app = app();
    room_tool(&mut app, "restroom");
    app.world_mut().resource_mut::<RoomTool>().bay = true;
    app.world_mut().resource_mut::<CursorOnPlane>().level = 1;
    lay_floor(&mut app, rect(30, 30, 32, 33));
    frame(&mut app, 30.5, 30.5, Mouse::Press);
    frame(&mut app, 32.5, 32.5, Mouse::Hold);
    let door = TilePos::new(31, 32, 1).south_edge();
    assert!(app.world().resource::<RoomPreview>().walls.contains(&(door, false)));
    assert!(!app.world().resource::<RoomPreview>().is_valid());
    app.world_mut().resource_mut::<Grid>().set_floor(TilePos::new(31, 33, 1), FloorId(1));
    let built = frame(&mut app, 32.5, 32.5, Mouse::Release);
    assert!(app.world().resource::<RoomPreview>().walls.contains(&(door, true)));
    for command in &built {
        apply_click(&mut app, std::slice::from_ref(command));
    }
    assert_eq!(app.world().resource::<Grid>().wall(door), WallId::DOORWAY);
}

#[test]
fn a_click_on_a_room_selects_it() {
    let mut app = app();
    let room = mirror_room(&mut app, 2, "shop", rect(10, 10, 13, 13));
    room_tool(&mut app, "lounge");
    let (_, sent) = drag(&mut app, (11.5, 11.5), (11.5, 11.5));
    assert!(sent.is_empty());
    assert_eq!(selected(&app), Some(room));
    // It stays selected with another tool out.
    select(&mut app, Tool::Object);
    frame(&mut app, 30.5, 30.5, Mouse::Hold);
    assert_eq!(selected(&app), Some(room));
    // The select tool picks rooms by their floor too.
    select(&mut app, Tool::Select);
    press_key(&mut app, KeyCode::Escape);
    assert_eq!(selected(&app), None);
    frame(&mut app, 12.5, 12.5, Mouse::Press);
    assert_eq!(selected(&app), Some(room));
}

#[test]
fn the_room_ghost_draws_the_dragged_tiles() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<StandardMaterial>>()
        .init_resource::<RoomPreview>()
        .init_resource::<view::WallDisplay>()
        .add_systems(Startup, ghost::spawn_room_ghost)
        .add_systems(Update, ghost::update_room_ghost);
    app.update();
    {
        let mut preview = app.world_mut().resource_mut::<RoomPreview>();
        preview.rect = Some(rect(1, 1, 2, 2));
        preview.color = [240, 138, 42];
        preview.tiles = rect(1, 1, 2, 2)
            .tiles()
            .map(|tile| (tile, TileMark::Valid))
            .collect();
    }
    app.update();
    let mut ghosts = app
        .world_mut()
        .query_filtered::<(&Visibility, Option<&Mesh3d>), With<ghost::RoomGhost>>();
    let (visibility, mesh) = ghosts.single(app.world()).unwrap();
    assert_eq!(*visibility, Visibility::Visible);
    assert!(mesh.is_some());
}

#[test]
fn bulldoze_picks_equipment_blueprint_instead_of_floor_behind_it() {
    use protocol::build::{Blueprint, BlueprintWork, PlacedObject};
    let mut app = app();
    select(&mut app, Tool::Bulldoze);
    let origin = TilePos::new(31, 31, 0);
    let entity = spawn_box(&mut app, 31, 31, view::PickKind::Object, 2.0);
    let object = PlacedObject {
        def: "drink_cabinet".into(), origin, rotation: Rotation::default(),
        size: protocol::defs::Footprint::new(1, 1),
        layer: protocol::defs::ObjectLayer::Standard, owner: None,
    };
    // A built ground-layer item must survive cancellation of equipment on it.
    let ground_entity = app.world_mut().spawn_empty().id();
    let mut ground = object.clone();
    ground.layer = protocol::defs::ObjectLayer::Ground;
    app.world_mut().resource_mut::<ObjectIndex>().insert(ground_entity, ground);
    let work = BlueprintWork::Object { object, cut: vec![] };
    app.world_mut().entity_mut(entity).insert((
        Blueprint { work: work.clone(), cost: 100, owner: None }, Visibility::Visible,
    ));
    app.world_mut().resource_mut::<Blueprints>().insert(entity, work, 100);
    // The projected ground point is behind the visible blueprint.
    frame(&mut app, 30.3, 30.5, Mouse::Press);
    let preview = app.world().resource::<Preview>();
    assert_eq!(preview.command, Some(BuildCommand::RemoveObject { tile: origin }));
    let plan = preview.result.as_ref().unwrap().as_ref().unwrap();
    assert!(matches!(plan.changes.as_slice(), [build::BuildChange::CancelBlueprint { .. }]));
    let sent = frame(&mut app, 30.3, 30.5, Mouse::Release);
    assert_eq!(sent, [BuildCommand::RemoveObject { tile: origin }]);
}

#[test]
fn six_selects_queue_and_x_selects_bulldoze() {
    let mut app = app();
    app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Digit6);
    app.update();
    assert_eq!(app.world().resource::<ActiveTool>().tool, Tool::Queue);
    app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::KeyX);
    app.update();
    assert_eq!(app.world().resource::<ActiveTool>().tool, Tool::Bulldoze);
    assert_eq!(Tool::Bulldoze.key_label(), "X");
}

#[test]
fn escape_can_close_the_object_list_after_right_click_cancels_placement() {
    let mut app = app();
    select(&mut app, Tool::Object);
    right_click(&mut app);
    assert_eq!(app.world().resource::<ActiveTool>().tool, Tool::Object);
    assert!(app.world().resource::<ActiveTool>().object.is_none());
    app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Escape);
    app.update();
    assert_eq!(app.world().resource::<ActiveTool>().tool, Tool::Select);
}

#[test]
fn right_click_cancels_an_active_bulldoze_drag_and_leaves_nothing_to_release() {
    let mut app = app();
    select(&mut app, Tool::Bulldoze);
    frame(&mut app, 10.5, 10.5, Mouse::Press);
    right_click(&mut app);
    assert_eq!(app.world().resource::<ActiveTool>().tool, Tool::Select);
    assert_eq!(*app.world().resource::<Gesture>(), Gesture::Idle);
    assert!(frame(&mut app, 10.5, 10.5, Mouse::Release).is_empty());
}

#[test]
fn noodle_counter_ghost_marks_the_working_side_and_refuses_a_wall_behind_it() {
    let mut app = app();
    let root = content::find_assets_root().unwrap();
    let metas = ModelMetas::load(&root, &app.world().resource::<GameData>().objects);
    app.insert_resource(metas);
    select(&mut app, Tool::Object);
    app.world_mut().resource_mut::<ActiveTool>().object = Some("noodle_counter".into());
    app.world_mut().resource_mut::<Grid>().set_wall(TilePos::new(30, 30, 0).north_edge(), WallId(1));
    frame(&mut app, 30.5, 30.5, Mouse::Hold);
    let preview = app.world().resource::<Preview>();
    let spot = preview.staff_spot.unwrap();
    assert!((spot.pos.x - 31.0).abs() < 0.001 && (spot.pos.z - 29.7).abs() < 0.001);
    assert_eq!(preview.result, Some(Err(BuildRejection::WallBlocksStaffPosition)));

    app.world_mut().resource_mut::<ActiveTool>().rotation = Rotation::quarter_turns(2);
    frame(&mut app, 30.5, 30.5, Mouse::Hold);
    let preview = app.world().resource::<Preview>();
    assert!((preview.staff_spot.unwrap().pos.z - 31.3).abs() < 0.001);
    assert!(preview.result.as_ref().unwrap().is_ok());

    app.world_mut().resource_mut::<ActiveTool>().object = Some("food_cabinet".into());
    frame(&mut app, 30.5, 30.5, Mouse::Hold);
    assert!(app.world().resource::<Preview>().staff_spot.is_none());
}

#[test]
fn move_ghost_waits_for_a_valid_destination_and_right_click_keeps_the_inspector() {
    let mut app = app();
    let tile = TilePos::new(30, 30, 0);
    let source = PlacedObject::new(
        app.world()
            .resource::<GameData>()
            .object("noodle_counter")
            .unwrap(),
        tile,
        Rotation::default(),
        None,
    );
    let entity = app.world_mut().spawn(source.clone()).id();
    app.world_mut()
        .resource_mut::<ObjectIndex>()
        .insert(entity, source.clone());
    app.world_mut().resource_mut::<Selection>().entity = Some(entity);
    select(&mut app, Tool::Move(entity));
    assert!(frame(&mut app, 30.5, 30.5, Mouse::Press).is_empty());
    assert_eq!(
        app.world().resource::<Preview>().result,
        Some(Err(BuildRejection::NothingToChange))
    );
    right_click(&mut app);
    assert_eq!(app.world().resource::<ActiveTool>().tool, Tool::Select);
    assert_eq!(app.world().resource::<Selection>().entity, Some(entity));
    frame(&mut app, 31.5, 32.5, Mouse::Release);
    select(&mut app, Tool::Move(entity));
    let commands = frame(&mut app, 31.5, 32.5, Mouse::Press);
    assert_eq!(
        commands,
        [BuildCommand::MoveObject {
            source,
            origin: TilePos::new(31, 32, 0),
            rotation: Rotation::default()
        }]
    );
    assert_eq!(app.world().resource::<ActiveTool>().tool, Tool::Select);
}

#[test]
fn paint_a_bent_queue_backtrack_and_erase() {
    use protocol::peons::QueuePaint;
    let mut app = app();
    select(&mut app, Tool::Queue);
    let tile = |x, z| TilePos::new(x, z, 0);
    let commands = |app: &mut App| {
        app.world_mut()
            .resource_mut::<Messages<QueuePaint>>()
            .drain()
            .collect::<Vec<_>>()
    };
    frame(&mut app, 10.5, 10.5, Mouse::Press);
    frame(&mut app, 12.5, 10.5, Mouse::Hold);
    frame(&mut app, 11.5, 10.5, Mouse::Hold);
    frame(&mut app, 11.5, 12.5, Mouse::Release);
    let path = vec![tile(10, 10), tile(11, 10), tile(11, 11), tile(11, 12)];
    assert_eq!(commands(&mut app), [QueuePaint::Paint(path)]);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::SuperLeft);
    frame(&mut app, 11.5, 12.5, Mouse::Press);
    assert_eq!(commands(&mut app), [QueuePaint::Erase(tile(11, 12))]);
    app.world_mut().resource_mut::<ButtonInput<KeyCode>>().release(KeyCode::SuperLeft);
    frame(&mut app, 11.5, 12.5, Mouse::Release);
    frame(&mut app, 10.5, 10.5, Mouse::Press);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Escape);
    frame(&mut app, 12.5, 10.5, Mouse::Release);
    assert!(commands(&mut app).is_empty());
}
