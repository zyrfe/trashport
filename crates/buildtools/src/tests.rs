//! Drives the gesture systems with synthetic input, no window needed.

use super::*;
use bevy::ecs::message::Messages;
use protocol::coords::EdgeAxis;

fn app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    let root = content::find_assets_root().expect("assets folder");
    let data = content::load_game_data(&root).expect("data");
    app.insert_resource(Site::from_map(&data.maps[0]))
        .insert_resource(data)
        .init_resource::<Grid>()
        .init_resource::<ObjectIndex>()
        .init_resource::<ModelMetas>()
        .init_resource::<CursorOnPlane>()
        .init_resource::<PointerOverUi>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ActiveTool>()
        .init_resource::<Gesture>()
        .init_resource::<Preview>()
        .add_message::<BuildCommand>()
        .add_systems(
            Update,
            (
                default_selections,
                tool_hotkeys,
                update_gesture,
                validate_preview,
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
fn frame(app: &mut App, x: f32, z: f32, mouse: Mouse) -> Vec<BuildCommand> {
    app.world_mut().resource_mut::<CursorOnPlane>().point = Some(Vec3::new(x, 0.0, z));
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
