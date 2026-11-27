//! Client-side build tools: picking on the selected level's floor plane,
//! drag gestures, a ghost preview, and sending [`BuildCommand`]s.
//!
//! The ghost is validated with the same [`build::plan`] the server runs, on
//! the client's replicated copy of the world, so green means the server will
//! accept it (barring a race with another player).
//!
//! Controls: 1-5 pick a tool, Esc returns to Select, R rotates an object.
//! Floor and wall tools drag with the left button; hold Ctrl, Alt or Cmd
//! while releasing to remove instead. Right-click cancels a drag.

use bevy::prelude::*;
use build::{BuildContext, BuildPlan, BuildRejection, ObjectIndex, Target};
use camera::{CameraSystems, CursorOnPlane, PointerOverUi};
use content::ModelMetas;
use grid::Grid;
use protocol::build::{BuildCommand, FloorId, WallId, footprint_rect, origin_centered_on};
use protocol::coords::{
    Level, Rotation, TilePos, TileRect, Vertex, WALL_THICKNESS, WallRun, level_floor_y,
};
use protocol::defs::GameData;
use protocol::site::Site;
use view::mesh::{Faces, MeshBuilder};

pub struct BuildToolsPlugin;

impl Plugin for BuildToolsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ActiveTool>()
            .init_resource::<Gesture>()
            .init_resource::<Preview>()
            .add_systems(Startup, spawn_ghost)
            .add_systems(
                Update,
                (
                    default_selections,
                    tool_hotkeys,
                    update_gesture,
                    validate_preview,
                    update_ghost,
                    draw_cursor_grid,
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
    Bulldoze,
}

impl Tool {
    pub const ALL: [Tool; 5] = [
        Tool::Select,
        Tool::Floor,
        Tool::Wall,
        Tool::Object,
        Tool::Bulldoze,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::Floor => "Floor",
            Tool::Wall => "Wall",
            Tool::Object => "Objects",
            Tool::Bulldoze => "Bulldoze",
        }
    }

    pub fn hotkey(self) -> KeyCode {
        match self {
            Tool::Select => KeyCode::Digit1,
            Tool::Floor => KeyCode::Digit2,
            Tool::Wall => KeyCode::Digit3,
            Tool::Object => KeyCode::Digit4,
            Tool::Bulldoze => KeyCode::Digit5,
        }
    }
}

/// The selected tool and what it builds.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct ActiveTool {
    pub tool: Tool,
    pub floor: FloorId,
    pub wall: WallId,
    /// Object definition id for the object tool.
    pub object: Option<String>,
    pub rotation: Rotation,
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
}

/// The command the current gesture would send, and how validation judged it.
#[derive(Resource, Clone, Debug, Default)]
pub struct Preview {
    pub command: Option<BuildCommand>,
    pub result: Option<Result<BuildPlan, BuildRejection>>,
}

fn default_selections(data: Res<GameData>, mut active: ResMut<ActiveTool>) {
    if active.floor.is_none() && !data.floors.is_empty() {
        active.floor = FloorId(1);
    }
    if active.wall.is_none() && !data.walls.is_empty() {
        active.wall = WallId(1);
    }
    if active.object.is_none() {
        active.object = data.objects.first().map(|def| def.id.clone());
    }
}

fn tool_hotkeys(
    keys: Res<ButtonInput<KeyCode>>,
    mut active: ResMut<ActiveTool>,
    mut gesture: ResMut<Gesture>,
) {
    for tool in Tool::ALL {
        if keys.just_pressed(tool.hotkey()) && active.tool != tool {
            active.tool = tool;
            *gesture = Gesture::Idle;
        }
    }
    if keys.just_pressed(KeyCode::Escape) {
        if *gesture != Gesture::Idle {
            *gesture = Gesture::Idle;
        } else {
            active.tool = Tool::Select;
        }
    }
    if keys.just_pressed(KeyCode::KeyR) && active.tool == Tool::Object {
        active.rotation = active.rotation.next();
    }
}

fn removing(keys: &ButtonInput<KeyCode>) -> bool {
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
    data: Res<GameData>,
    objects: Res<ObjectIndex>,
    mut gesture: ResMut<Gesture>,
    mut preview: ResMut<Preview>,
    mut send: MessageWriter<BuildCommand>,
) {
    if buttons.just_pressed(MouseButton::Right) {
        *gesture = Gesture::Idle;
    }
    let level = cursor.level;
    let Some(point) = cursor.point else {
        preview.command = None;
        return;
    };
    let tile = TilePos::from_world(point, level);
    let vertex = Vertex::nearest(point, level);
    let pressed = buttons.just_pressed(MouseButton::Left) && !over_ui.0;
    let released = buttons.just_released(MouseButton::Left);
    let remove = removing(&keys);

    let command = match active.tool {
        Tool::Select => None,
        Tool::Floor => {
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
        Tool::Wall => {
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
        Tool::Object => active.object.as_ref().and_then(|id| {
            let def = data.object(id)?;
            let size = def.footprint().rotated(active.rotation);
            Some(BuildCommand::PlaceObject {
                def: id.clone(),
                origin: origin_centered_on(tile, size),
                rotation: active.rotation,
            })
        }),
        Tool::Bulldoze => {
            if pressed {
                *gesture = Gesture::Tiles { start: tile };
            }
            match *gesture {
                Gesture::Tiles { start } if start.with_level(level) != tile => {
                    Some(BuildCommand::RemoveFloor {
                        rect: TileRect::from_corners(start.with_level(level), tile),
                    })
                }
                _ if objects.top_at(tile).is_some() => Some(BuildCommand::RemoveObject { tile }),
                _ => Some(BuildCommand::RemoveFloor {
                    rect: TileRect::single(tile),
                }),
            }
        }
    };

    let completes = match active.tool {
        Tool::Object => pressed,
        Tool::Floor | Tool::Wall | Tool::Bulldoze => released && *gesture != Gesture::Idle,
        Tool::Select => false,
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

fn validate_preview(
    grid: Res<Grid>,
    site: Option<Res<Site>>,
    data: Res<GameData>,
    objects: Res<ObjectIndex>,
    mut preview: ResMut<Preview>,
) {
    let Some(site) = site else {
        preview.result = None;
        return;
    };
    if !preview.is_changed() && !grid.is_changed() && !objects.is_changed() {
        return;
    }
    let ctx = BuildContext {
        grid: &grid,
        site: &site,
        data: &data,
        objects: &objects,
    };
    let result = preview
        .command
        .as_ref()
        .map(|command| build::plan(&ctx, command, None));
    preview.bypass_change_detection().result = result;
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
    mut meshes: ResMut<Assets<Mesh>>,
    ghost: Single<(Entity, &mut Visibility), With<Ghost>>,
) {
    if !preview.is_changed() {
        return;
    }
    let (entity, mut visibility) = ghost.into_inner();
    let mut mesh = MeshBuilder::default();
    if let (Some(command), Some(result)) = (&preview.command, &preview.result) {
        build_ghost(&mut mesh, command, result, &data, &metas, &objects);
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

fn build_ghost(
    mesh: &mut MeshBuilder,
    command: &BuildCommand,
    result: &Result<BuildPlan, BuildRejection>,
    data: &GameData,
    metas: &ModelMetas,
    objects: &ObjectIndex,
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
        BuildCommand::PlaceWalls { run, .. } | BuildCommand::RemoveWalls { run } => {
            let removal = matches!(command, BuildCommand::RemoveWalls { .. });
            let half = WALL_THICKNESS * 0.5 + 0.02;
            for edge in run.edges() {
                let color = match (ok(Target::Edge(edge)), removal) {
                    (true, false) => VALID,
                    (true, true) => REMOVE,
                    (false, _) => INVALID,
                };
                let (a, b) = (edge.start().world(), edge.end().world());
                let min = a.min(b) - Vec3::new(half, 0.0, half);
                let max = a.max(b) + Vec3::new(half, 3.05, half);
                mesh.cuboid(min, max, color, Faces::NO_BOTTOM);
            }
        }
        BuildCommand::PlaceObject {
            def,
            origin,
            rotation,
        } => {
            let Some(def) = data.object(def) else { return };
            let size = def.footprint().rotated(*rotation);
            let rect = footprint_rect(*origin, size);
            let color = if result.is_ok() { VALID } else { INVALID };
            let y = level_floor_y(origin.level);
            let height = view::placeholder_height(def, metas).max(0.1) + 0.05;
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
            let Some(object) = objects.top_at(*tile).and_then(|entity| objects.get(entity)) else {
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
    over_ui: Res<PointerOverUi>,
    mut gizmos: Gizmos,
) {
    if active.tool == Tool::Select || over_ui.0 {
        return;
    }
    let Some(point) = cursor.point else { return };
    draw_grid_around(&mut gizmos, point, cursor.level);
    if active.tool == Tool::Wall {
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
