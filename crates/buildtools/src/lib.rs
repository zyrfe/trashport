//! Client-side build tools: picking on the selected level's floor plane,
//! drag gestures, a ghost preview, and sending [`BuildCommand`]s.
//!
//! The ghost is validated with the same [`build::plan`] the server runs, on
//! the client's replicated copy of the world, so green means the server will
//! accept it (barring a race with another player).
//!
//! Controls: 1-6 pick a tool, Esc returns to Select, R rotates an object.
//! With the Select tool, a click selects the object, ship or peon under the
//! cursor, or the room whose floor it is (see [`selection`]); Esc or a click
//! on empty ground clears it. Floor and wall tools drag with the left
//! button; hold Ctrl, Alt or Cmd while releasing to remove instead.
//! Click a wall face or grid edge to fit a door. Right-click puts down
//! the current object or door, or cancels a drag. The Rooms tool blocks
//! out and designates rooms ([`room_tool`]).

use bevy::prelude::*;
use build::{Blueprints, BuildContext, BuildPlan, BuildRejection, ObjectIndex, Target};
use camera::{CameraSystems, CursorOnPlane, PointerOverUi, WorldRightClick};
use content::ModelMetas;
use grid::Grid;
use protocol::build::{BuildCommand, PlacedObject, FloorId, WallId, footprint_rect, origin_centered_on};
use protocol::coords::{
    Edge, Level, Rotation, TilePos, TileRect, Vertex, WallRun, level_floor_y,
};
use protocol::defs::GameData;
use protocol::site::Site;
use std::collections::HashMap;

use view::ModelParts;
use view::mesh::{Faces, MeshBuilder};

pub mod carry;
mod ghost;
mod picking;
mod queue_tool;
pub mod room_tool;
pub mod selection;

pub use room_tool::{RoomAction, RoomMode, RoomPreview, RoomTool, TileMark};
pub use carry::{Carry, Held};
pub use selection::Selection;

pub struct BuildToolsPlugin;

impl Plugin for BuildToolsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(carry::CarryPlugin);
        app.init_resource::<ActiveTool>()
            .init_resource::<queue_tool::Stroke>()
            .init_resource::<Selection>()
            .init_resource::<Gesture>()
            .init_resource::<Preview>()
            .init_resource::<GhostMaterials>()
            .init_resource::<RoomTool>()
            .init_resource::<RoomPreview>()
            .init_resource::<room_tool::PendingRooms>()
            .add_systems(
                Startup,
                (
                    default_selections,
                    spawn_ghost,
                    spawn_ghost_model,
                    ghost::spawn_room_ghost,
                ),
            )
            .add_systems(
                Update,
                (
                    room_tool::default_room_kind,
                    tool_hotkeys,
                    update_gesture,
                    room_tool::update_room_gesture,
                    room_tool::send_pending_rooms,
                    selection::click_to_select,
                    selection::drop_stale_selection,
                    (validate_preview, confirm_move).chain(),
                    update_ghost,
                    update_ghost_model,
                    ghost::update_room_ghost,
                    ghost::update_room_highlight,
                    (queue_tool::paint, queue_tool::draw, draw_cursor_grid).chain(),
                    selection::draw_selection,
                )
                    .chain()
                    .after(CameraSystems)
                    .in_set(BuildToolSystems),
            );
    }
}

/// The build tool systems in `Update`.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct BuildToolSystems;

/// The tools on the toolbar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tool {
    #[default]
    Select,
    Floor,
    Wall,
    Object,
    /// Blocking out and designating rooms.
    Rooms,
    Queue,
    Bulldoze,
    Move(Entity),
}

impl Tool {
    pub const ALL: [Tool; 7] = [
        Tool::Select,
        Tool::Floor,
        Tool::Wall,
        Tool::Object,
        Tool::Rooms,
        Tool::Queue,
        Tool::Bulldoze,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Tool::Move(_) => "Move",
            Tool::Select => "Select",
            Tool::Floor => "Floor",
            Tool::Wall => "Wall",
            Tool::Object => "Objects",
            Tool::Rooms => "Rooms",
            Tool::Queue => "Queue",
            Tool::Bulldoze => "Bulldoze",
        }
    }

    pub fn hotkey(self) -> Option<KeyCode> {
        Some(match self {
            Tool::Move(_) => return None,
            Tool::Select => KeyCode::Digit1,
            Tool::Floor => KeyCode::Digit2,
            Tool::Wall => KeyCode::Digit3,
            Tool::Object => KeyCode::Digit4,
            Tool::Rooms => KeyCode::Digit5,
            Tool::Queue => KeyCode::Digit6,
            Tool::Bulldoze => KeyCode::KeyX,
        })
    }

    /// The shortcut shown on the toolbar.
    pub fn key_label(self) -> &'static str {
        match self {
            Tool::Move(_) => "",
            Tool::Select => "1",
            Tool::Floor => "2",
            Tool::Wall => "3",
            Tool::Object => "4",
            Tool::Rooms => "5",
            Tool::Queue => "6",
            Tool::Bulldoze => "X",
        }
    }
}

/// The selected tool and what it builds.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct ActiveTool {
    pub tool: Tool,
    pub floor: FloorId,
    pub wall: WallId,
    /// Held object definition, or `None` when browsing the Objects palette.
    pub object: Option<String>,
    pub rotation: Rotation,
}

impl ActiveTool {
    fn can_inspect(&self) -> bool {
        self.tool == Tool::Select || (self.tool == Tool::Object && self.object.is_none())
    }

    /// The doorway currently held from either construction palette.
    pub fn doorway(&self, rooms: &RoomTool, data: &GameData) -> Option<WallId> {
        match self.tool {
            Tool::Rooms if rooms.mode == RoomMode::Door && data.wall_passable(rooms.door) => Some(rooms.door),
            Tool::Wall if data.wall_passable(self.wall) => Some(self.wall),
            _ => None,
        }
    }
}

/// A drag in progress.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub enum Gesture {
    #[default]
    Idle,
    Tiles {
        start: TilePos,
    },
    Edges {
        start: Vertex,
    },
    Queue,
    Door(Edge),
    MoveDoor(Edge),
    /// The tile or wall edge where demolition began.
    Bulldoze(Target),
    /// A room tool drag.
    Room {
        start: TilePos,
    },
}

/// The command the current gesture would send, and how validation judged it.
#[derive(Resource, Clone, Debug, Default)]
pub struct Preview {
    pub command: Option<BuildCommand>,
    pub result: Option<Result<BuildPlan, BuildRejection>>,
    /// For an object: the room it would stand in, and whether it counts.
    pub room: Option<ObjectRoom>,
    pub staff_spot: Option<content::Pose>,
}

/// Which room an object being placed would land in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectRoom {
    pub room: rooms::RoomId,
    /// Its whole footprint is inside, so it counts for the room.
    pub inside: bool,
}

/// The room an object's footprint lands in: the one with most of its tiles.
pub fn object_room(map: &rooms::RoomMap, rect: TileRect) -> Option<ObjectRoom> {
    let mut best: Option<(rooms::RoomId, usize)> = None;
    let mut counts: HashMap<rooms::RoomId, usize> = HashMap::new();
    for tile in rect.tiles() {
        if let Some(id) = map.at(tile) {
            *counts.entry(id).or_default() += 1;
        }
    }
    for (id, n) in counts {
        if best.is_none_or(|(b, bn)| n > bn || (n == bn && id < b)) {
            best = Some((id, n));
        }
    }
    best.map(|(room, n)| ObjectRoom {
        room,
        inside: n == rect.area(),
    })
}

fn default_selections(data: Res<GameData>, mut active: ResMut<ActiveTool>) {
    if active.floor.is_none() && !data.floors.is_empty() {
        active.floor = FloorId(1);
    }
    if active.wall.is_none() && !data.walls.is_empty() {
        active.wall = WallId(1);
    }
    if active.object.is_none() {
        active.object = data
            .objects
            .iter()
            .find(|def| def.buildable)
            .map(|def| def.id.clone());
    }
}

fn tool_hotkeys(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    mut right_clicks: MessageReader<WorldRightClick>,
    captured: Option<Res<camera::KeyboardCaptured>>,
    mut active: ResMut<ActiveTool>,
    mut gesture: ResMut<Gesture>,
    mut selection: ResMut<Selection>,
    mut rooms: ResMut<RoomTool>,
    mut press_dropped_gesture: Local<bool>,
) {
    // A right press drops a gesture at once, even when it becomes a camera
    // pan. The click it makes has then backed out its one step already.
    if buttons.just_pressed(MouseButton::Right) {
        *press_dropped_gesture = *gesture != Gesture::Idle;
        *gesture = Gesture::Idle;
    }
    if right_clicks.read().count() > 0 {
        let dropped_drag = std::mem::take(&mut *press_dropped_gesture);
        if !dropped_drag || active.tool == Tool::Bulldoze {
            cancel_world_action(&mut active, &mut gesture, &mut rooms);
        }
    }
    if captured.is_some_and(|c| c.0) {
        return;
    }
    for tool in Tool::ALL {
        if tool.hotkey().is_some_and(|key| keys.just_pressed(key)) && active.tool != tool {
            active.tool = tool;
            *gesture = Gesture::Idle;
        }
    }
    if keys.just_pressed(KeyCode::Escape) {
        back_out(&mut active, &mut gesture, &mut selection, &mut rooms);
    }
    if keys.just_pressed(KeyCode::KeyR) && (matches!(active.tool, Tool::Move(_)) || active.tool == Tool::Object && active.object.is_some()) {
        active.rotation = active.rotation.next();
    }
}

/// Right click cancels work on the cursor without dismissing inspectors or
/// the Objects palette. Esc separately unwinds the interface.
fn cancel_world_action(active: &mut ActiveTool, gesture: &mut Gesture, rooms: &mut RoomTool) {
    *gesture = Gesture::Idle;
    match active.tool {
        Tool::Object => active.object = None,
        Tool::Select => {},
        _ => {
            active.tool = Tool::Select;
            rooms.mode = RoomMode::Designate;
        }
    }
}

/// One step back for Esc: drop the gesture in progress, else close the
/// selection, else put the tool away. The room
/// tool comes back designating, not fitting doors.
fn back_out(
    active: &mut ActiveTool,
    gesture: &mut Gesture,
    selection: &mut Selection,
    rooms: &mut RoomTool,
) {
    if *gesture != Gesture::Idle {
        *gesture = Gesture::Idle;
    } else if matches!(active.tool, Tool::Move(_)) {
        active.tool = Tool::Select;
    } else if selection.entity.is_some() {
        selection.entity = None;
    } else {
        active.tool = Tool::Select;
        rooms.mode = RoomMode::Designate;
    }
}

pub(crate) fn removing(keys: &ButtonInput<KeyCode>) -> bool {
    keys.any_pressed([
        KeyCode::ControlLeft,
        KeyCode::ControlRight,
        KeyCode::AltLeft,
        KeyCode::AltRight,
        KeyCode::SuperLeft,
        KeyCode::SuperRight,
    ])
}

/// Turns mouse input on the level plane into a preview command, and sends
/// it when the gesture completes.
fn update_gesture(
    cursor: Res<CursorOnPlane>,
    over_ui: Res<PointerOverUi>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    active: Res<ActiveTool>,
    rooms: Res<RoomTool>,
    data: Res<GameData>,
    picker: picking::ConstructionPicker,
    mut gesture: ResMut<Gesture>,
    mut preview: ResMut<Preview>,
    mut send: MessageWriter<BuildCommand>,
) {
    let level = cursor.level;
    let pressed = buttons.just_pressed(MouseButton::Left) && !over_ui.0;
    let released = buttons.just_released(MouseButton::Left);
    let remove = removing(&keys);

    let doorway = active.doorway(&rooms, &data);
    let command = match (active.tool, cursor.point, doorway) {
        (_, _, Some(_)) if over_ui.0 => None,
        (_, _, Some(wall)) => picker.door_edge(&cursor).and_then(|edge| {
            if pressed && !buttons.pressed(MouseButton::Right) {
                *gesture = if !remove && picker.movable_door(edge, &data) {
                    Gesture::MoveDoor(edge)
                } else {
                    Gesture::Door(edge)
                };
            }
            let start = match *gesture {
                Gesture::MoveDoor(from) => {
                    return (from != edge).then_some(BuildCommand::MoveDoor { from, to: edge });
                }
                Gesture::Door(start) => start,
                _ => edge,
            };
            let run = picking::aligned_run(start, edge)?;
            Some(if remove {
                BuildCommand::RemoveWalls { run }
            } else {
                BuildCommand::PlaceWalls { run, wall }
            })
        }),
        (Tool::Floor, Some(point), _) => {
            let tile = TilePos::from_world(point, level);
            if pressed {
                *gesture = Gesture::Tiles { start: tile };
            }
            let rect = match *gesture {
                Gesture::Tiles { start } => TileRect::from_corners(start.with_level(level), tile),
                _ => TileRect::single(tile),
            };
            Some(if remove {
                BuildCommand::RemoveFloor { rect }
            } else {
                BuildCommand::PlaceFloor {
                    rect,
                    floor: active.floor,
                }
            })
        }
        (Tool::Wall, Some(point), _) => {
            let vertex = Vertex::nearest(point, level);
            if pressed {
                *gesture = Gesture::Edges { start: vertex };
            }
            match *gesture {
                Gesture::Edges { start } => {
                    let run = WallRun::between(start, vertex);
                    (run.len > 0).then_some(if remove {
                        BuildCommand::RemoveWalls { run }
                    } else {
                        BuildCommand::PlaceWalls {
                            run,
                            wall: active.wall,
                        }
                    })
                }
                _ => None,
            }
        }
        (Tool::Move(entity), Some(point), _) if !over_ui.0 => {
            picker.index.get(entity).and_then(|source| {
                let size = data.object(&source.def)?.footprint().rotated(active.rotation);
                Some(BuildCommand::MoveObject {
                    source: source.clone(),
                    origin: origin_centered_on(TilePos::from_world(point, level), size),
                    rotation: active.rotation,
                })
            })
        }
        (Tool::Object, Some(point), _) => active.object.as_ref().and_then(|id| {
            let tile = TilePos::from_world(point, level);
            let def = data.object(id)?;
            let size = def.footprint().rotated(active.rotation);
            Some(BuildCommand::PlaceObject {
                def: id.clone(),
                origin: origin_centered_on(tile, size),
                rotation: active.rotation,
            })
        }),
        (Tool::Bulldoze, _, _) if !over_ui.0 => picker.bulldoze_command(
            &cursor,
            pressed && !buttons.pressed(MouseButton::Right),
            &mut gesture,
        ),
        _ => None,
    };

    let completes = match active.tool {
        _ if doorway.is_some() => released && matches!(*gesture, Gesture::Door(_) | Gesture::MoveDoor(_)),
        Tool::Object => pressed && !buttons.pressed(MouseButton::Right),
        Tool::Bulldoze => released && matches!(*gesture, Gesture::Bulldoze(_)),
        Tool::Floor | Tool::Wall => released && *gesture != Gesture::Idle,
        Tool::Select | Tool::Rooms | Tool::Queue | Tool::Move(_) => false,
    };
    if completes {
        if let Some(command) = &command {
            send.write(command.clone());
        }
        *gesture = Gesture::Idle;
    }
    if preview.command != command {
        preview.command = command;
    }
}

fn confirm_move(
    buttons: Res<ButtonInput<MouseButton>>,
    over_ui: Res<PointerOverUi>,
    preview: Res<Preview>,
    objects: Res<ObjectIndex>,
    mut active: ResMut<ActiveTool>,
    mut send: MessageWriter<BuildCommand>,
) {
    let Tool::Move(entity) = active.tool else {
        return;
    };
    if objects.get(entity).is_none() {
        active.tool = Tool::Select;
        return;
    }
    if !over_ui.0
        && buttons.just_pressed(MouseButton::Left)
        && !buttons.pressed(MouseButton::Right)
        && let Some(command @ BuildCommand::MoveObject { .. }) = &preview.command
        && matches!(preview.result, Some(Ok(_)))
    {
        send.write(command.clone());
        active.tool = Tool::Select;
    }
}

/// The model and pose shown on the cursor for new and existing equipment.
fn object_destination(command: &BuildCommand) -> Option<(&str, TilePos, Rotation)> {
    match command {
        BuildCommand::PlaceObject { def, origin, rotation } => Some((def, *origin, *rotation)),
        BuildCommand::MoveObject { source, origin, rotation } => Some((&source.def, *origin, *rotation)),
        _ => None,
    }
}

fn validate_preview(
    metas: Res<ModelMetas>,
    grid: Res<Grid>,
    site: Option<Res<Site>>,
    data: Res<GameData>,
    objects: Res<ObjectIndex>,
    plans: Res<Blueprints>,
    map: Res<rooms::RoomMap>,
    mut preview: ResMut<Preview>,
) {
    let Some(site) = site else {
        preview.result = None;
        return;
    };
    if !preview.is_changed()
        && !metas.is_changed()
        && !data.is_changed()
        && !grid.is_changed()
        && !objects.is_changed()
        && !plans.is_changed()
        && !map.is_changed()
    {
        return;
    }
    let placement = preview.command.as_ref().and_then(object_destination).and_then(|(id, origin, rotation)| {
        let def = data.object(id)?;
        Some((def, PlacedObject::new(def, origin, rotation, None)))
    });
    let room = placement.as_ref().and_then(|(_, object)| {
        object_room(&map, footprint_rect(object.origin, object.size))
    });
    let staff_spot = placement.and_then(|(def, object)| metas.staff_pose(&object, def));
    if preview.staff_spot != staff_spot {
        preview.staff_spot = staff_spot;
    }
    if preview.room != room {
        preview.room = room;
    }
    let ctx = BuildContext {
        grid: &grid,
        site: &site,
        data: &data,
        objects: &objects,
        plans: Some(&plans),
        metas: &metas,
        moving: None,
    };
    let result = preview
        .command
        .as_ref()
        .map(|command| build::plan(&ctx, command, None));
    // Mark it changed only when the verdict changes, so the ghost redraws
    // when the world changes under a cursor that stays put.
    if preview.result != result {
        preview.result = result;
    }
}

#[derive(Component)]
struct Ghost;

fn spawn_ghost(mut commands: Commands, mut materials: ResMut<Assets<StandardMaterial>>) {
    commands.spawn((
        Ghost,
        Transform::IDENTITY,
        Visibility::Hidden,
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::WHITE,
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..default()
        })),
    ));
}

const VALID: [f32; 4] = [0.25, 0.95, 0.35, 0.45];
const INVALID: [f32; 4] = [1.0, 0.2, 0.15, 0.5];
const REMOVE: [f32; 4] = [1.0, 0.55, 0.1, 0.5];

/// Rebuilds the ghost mesh when the preview changes.
fn update_ghost(
    mut commands: Commands,
    preview: Res<Preview>,
    data: Res<GameData>,
    metas: Res<ModelMetas>,
    objects: Res<ObjectIndex>,
    plans: Res<Blueprints>,
    walls: Res<view::WallDisplay>,
    parts: Res<ModelParts>,
    mut meshes: ResMut<Assets<Mesh>>,
    ghost: Single<(Entity, &mut Visibility), With<Ghost>>,
    mut seen_generation: Local<u32>,
) {
    if !preview.is_changed() && !walls.is_changed() && *seen_generation == parts.generation {
        return;
    }
    *seen_generation = parts.generation;
    let (entity, mut visibility) = ghost.into_inner();
    let mut mesh = MeshBuilder::default();
    if let (Some(command), Some(result)) = (&preview.command, &preview.result) {
        let model_shown = object_destination(command)
            .and_then(|(id, _, _)| data.object(id))
            .and_then(|def| parts.get(&def.model_path()))
            .is_some_and(|parts| !parts.is_empty());
        if let Some(spot) = preview.staff_spot {
            ghost::staff_footprints(&mut mesh, spot, result.is_err());
        }
        build_ghost(
            &mut mesh,
            command,
            result,
            &data,
            &metas,
            &objects,
            &plans,
            model_shown,
            walls.height(),
        );
    }
    if mesh.is_empty() {
        *visibility = Visibility::Hidden;
        return;
    }
    *visibility = Visibility::Visible;
    commands
        .entity(entity)
        .insert(Mesh3d(meshes.add(mesh.build())));
}

/// The object being placed, drawn with its real model in a see-through tint.
#[derive(Component)]
struct GhostModel {
    /// The model path and validity currently shown.
    shown: Option<(String, bool)>,
}

/// See-through copies of model materials, tinted for valid or invalid.
#[derive(Resource, Default)]
struct GhostMaterials(HashMap<(AssetId<StandardMaterial>, bool), Handle<StandardMaterial>>);

fn spawn_ghost_model(mut commands: Commands) {
    commands.spawn((
        GhostModel { shown: None },
        Transform::IDENTITY,
        Visibility::Hidden,
    ));
}

/// Shows the object under the cursor as its own model, tinted green when it
/// can be placed and red when it cannot.
fn update_ghost_model(
    mut commands: Commands,
    preview: Res<Preview>,
    data: Res<GameData>,
    asset_server: Res<AssetServer>,
    mut parts: ResMut<ModelParts>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut tinted: ResMut<GhostMaterials>,
    ghost: Single<(Entity, &mut GhostModel, &mut Transform, &mut Visibility)>,
) {
    let (entity, mut ghost, mut transform, mut visibility) = ghost.into_inner();
    let wanted = preview.command.as_ref().and_then(object_destination).and_then(|(id, origin, rotation)| {
        let def = data.object(id)?;
        let valid = preview.result.as_ref()?.is_ok();
        let path = def.model_path();
        let model = parts.get_or_load(&asset_server, &path)?;
        let size = def.footprint().rotated(rotation);
        let at = protocol::build::footprint_center(origin, size) + Vec3::Y * 0.02;
        Some((path, valid, model, at, rotation.yaw()))
    });
    let Some((path, valid, model, at, yaw)) = wanted else {
        visibility.set_if_neq(Visibility::Hidden);
        return;
    };
    let next = Transform::from_translation(at).with_rotation(Quat::from_rotation_y(yaw));
    transform.set_if_neq(next);
    visibility.set_if_neq(Visibility::Visible);
    let key = Some((path, valid));
    if ghost.shown == key {
        return;
    }
    ghost.shown = key;
    commands.entity(entity).despawn_related::<Children>();
    let tint = if valid {
        Color::srgb(0.35, 1.0, 0.45)
    } else {
        Color::srgb(1.0, 0.25, 0.2)
    };
    for part in model.iter() {
        let material = tinted
            .0
            .entry((part.material.id(), valid))
            .or_insert_with(|| {
                let mut copy = materials.get(&part.material).cloned().unwrap_or_default();
                let base = copy.base_color.to_linear().mix(&tint.to_linear(), 0.55);
                copy.base_color = Color::from(base).with_alpha(0.62);
                copy.emissive = tint.to_linear() * 0.35;
                copy.alpha_mode = AlphaMode::Blend;
                materials.add(copy)
            })
            .clone();
        commands.spawn((
            Mesh3d(part.mesh.clone()),
            MeshMaterial3d(material),
            part.transform,
            ChildOf(entity),
            bevy::light::NotShadowCaster,
        ));
    }
}

fn build_ghost(
    mesh: &mut MeshBuilder,
    command: &BuildCommand,
    result: &Result<BuildPlan, BuildRejection>,
    data: &GameData,
    metas: &ModelMetas,
    objects: &ObjectIndex,
    plans: &Blueprints,
    model_shown: bool,
    wall_height: f32,
) {
    let ok = |target: Target| match result {
        Ok(plan) => !plan.is_skipped(target),
        Err(_) => false,
    };
    let tile_box = |mesh: &mut MeshBuilder, tile: TilePos, color: [f32; 4]| {
        let y = level_floor_y(tile.level);
        mesh.cuboid(
            Vec3::new(tile.x as f32 + 0.04, y + 0.07, tile.z as f32 + 0.04),
            Vec3::new(tile.x as f32 + 0.96, y + 0.12, tile.z as f32 + 0.96),
            color,
            Faces::NO_BOTTOM,
        );
    };
    match command {
        BuildCommand::PlaceFloor { rect, .. } | BuildCommand::RemoveFloor { rect } => {
            let removal = matches!(command, BuildCommand::RemoveFloor { .. });
            for tile in rect.tiles() {
                let color = match (ok(Target::Tile(tile)), removal) {
                    (true, false) => VALID,
                    (true, true) => REMOVE,
                    (false, _) => INVALID,
                };
                tile_box(mesh, tile, color);
            }
        }
        BuildCommand::MoveDoor { from, to } => {
            ghost::wall_segment(mesh, *from, true, wall_height, REMOVE);
            ghost::wall_segment(mesh, *to, true, wall_height, if result.is_ok() { VALID } else { INVALID });
        }
        BuildCommand::PlaceWalls { run, .. } | BuildCommand::RemoveWalls { run } => {
            let removal = matches!(command, BuildCommand::RemoveWalls { .. });
            let doorway =
                matches!(command, BuildCommand::PlaceWalls { wall, .. } if data.wall_passable(*wall));
            for edge in run.edges() {
                let color = match (ok(Target::Edge(edge)), removal) {
                    (true, false) => VALID,
                    (true, true) => REMOVE,
                    (false, _) => INVALID,
                };
                ghost::wall_segment(mesh, edge, doorway, wall_height, color);
            }
        }
        BuildCommand::PlaceObject {
            def,
            origin,
            rotation,
        } | BuildCommand::MoveObject { source: PlacedObject { def, .. }, origin, rotation } => {
            let Some(def) = data.object(def) else { return };
            let size = def.footprint().rotated(*rotation);
            let rect = footprint_rect(*origin, size);
            let color = if result.is_ok() { VALID } else { INVALID };
            let y = level_floor_y(origin.level);
            // With the real model drawn as the ghost, only mark the footprint.
            let height = if model_shown {
                0.06
            } else {
                view::placeholder_height(def, metas).max(0.1) + 0.05
            };
            mesh.cuboid(
                Vec3::new(rect.min_x as f32 + 0.03, y + 0.01, rect.min_z as f32 + 0.03),
                Vec3::new(
                    rect.max_x as f32 + 0.97,
                    y + height,
                    rect.max_z as f32 + 0.97,
                ),
                color,
                Faces::NO_BOTTOM,
            );
            // An arrow-ish tab on the front edge shows the facing.
            let center = protocol::build::footprint_center(*origin, size);
            let facing = rotation.facing().as_vec2();
            let reach = Vec2::new(size.w as f32, size.d as f32) * 0.5 * facing.abs();
            let tip = Vec3::new(
                center.x + facing.x * (reach.x + 0.35),
                y + 0.02,
                center.z + facing.y * (reach.y + 0.35),
            );
            mesh.cuboid(
                tip - Vec3::new(0.25, 0.0, 0.25),
                tip + Vec3::new(0.25, 0.06, 0.25),
                color,
                Faces::NO_BOTTOM,
            );
        }
        BuildCommand::RemoveObject { tile } => {
            let Some(object) = picking::top_object(&objects, plans, *tile).and_then(|entity| plans.objects().get(entity).or_else(|| objects.get(entity))) else {
                return;
            };
            let rect = footprint_rect(object.origin, object.size);
            let y = level_floor_y(object.origin.level);
            let height = data
                .object(&object.def)
                .map_or(1.0, |def| view::placeholder_height(def, metas))
                + 0.1;
            mesh.cuboid(
                Vec3::new(rect.min_x as f32 - 0.02, y, rect.min_z as f32 - 0.02),
                Vec3::new(
                    rect.max_x as f32 + 1.02,
                    y + height,
                    rect.max_z as f32 + 1.02,
                ),
                REMOVE,
                Faces::NO_BOTTOM,
            );
        }
    }
}

/// A faint grid around the cursor while a build tool is active.
fn draw_cursor_grid(
    cursor: Res<CursorOnPlane>,
    active: Res<ActiveTool>,
    data: Res<GameData>,
    over_ui: Res<PointerOverUi>,
    mut gizmos: Gizmos,
) {
    if active.can_inspect() || over_ui.0 {
        return;
    }
    let Some(point) = cursor.point else { return };
    draw_grid_around(&mut gizmos, point, cursor.level);
    if active.tool == Tool::Wall && !data.wall_passable(active.wall) {
        let vertex = Vertex::nearest(point, cursor.level).world() + Vec3::Y * 0.1;
        gizmos.sphere(Isometry3d::from_translation(vertex), 0.18, Color::WHITE);
    }
}

fn draw_grid_around(gizmos: &mut Gizmos, point: Vec3, level: Level) {
    let radius: i32 = 6;
    let y = level_floor_y(level) + 0.13;
    let cx = point.x.round() as i32;
    let cz = point.z.round() as i32;
    for i in -radius..=radius {
        let fade = 1.0 - i.abs() as f32 / (radius as f32 + 1.0);
        let color = Color::srgba(1.0, 1.0, 1.0, 0.35 * fade);
        let (x, z) = ((cx + i) as f32, (cz + i) as f32);
        let (min_x, max_x) = ((cx - radius) as f32, (cx + radius) as f32);
        let (min_z, max_z) = ((cz - radius) as f32, (cz + radius) as f32);
        gizmos.line(Vec3::new(x, y, min_z), Vec3::new(x, y, max_z), color);
        gizmos.line(Vec3::new(min_x, y, z), Vec3::new(max_x, y, z), color);
    }
}

#[cfg(test)]
mod tests;
