//! The room tool's ghost: the dragged rectangle's tiles tinted in the room
//! type's colour (red where they cannot join, orange where they leave), an
//! outline, and see-through walls where a bay would put them up.

use bevy::prelude::*;
use protocol::coords::{Edge, TileRect, WALL_THICKNESS, level_floor_y};
use protocol::rooms::Room;
use view::mesh::{FLOOR_TOP, Faces, MeshBuilder, linear};

use crate::{ActiveTool, RoomPreview, Selection, TileMark, Tool};

/// Two boot prints on the floor, facing the same way as the worker.
pub(crate) fn staff_footprints(mesh: &mut MeshBuilder, spot: content::Pose, invalid: bool) {
    let tint = if invalid { super::INVALID } else { [0.12, 0.86, 1.0, 0.95] };
    let turn = Quat::from_rotation_y(spot.yaw);
    let point = |x, z| spot.pos + turn * Vec3::new(x, 0.14, z);
    for x in [-0.14, 0.14] {
        // The broader toe and separate heel make the facing visible from above.
        for (back, front, heel, toe) in [(-0.20, -0.08, 0.06, 0.06), (-0.046, 0.18, 0.066, 0.086)] {
            mesh.quad([
                point(x - heel, back), point(x - toe, front),
                point(x + toe, front), point(x + heel, back),
            ], Vec3::Y, tint);
        }
    }
}

#[derive(Component)]
pub(crate) struct RoomGhost;

pub(crate) fn spawn_room_ghost(
    mut commands: Commands,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        RoomGhost,
        Transform::IDENTITY,
        Visibility::Hidden,
        bevy::light::NotShadowCaster,
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::WHITE,
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..default()
        })),
    ));
}

const INVALID: [f32; 4] = [1.0, 0.18, 0.12, 0.55];
const REMOVE: [f32; 4] = [1.0, 0.55, 0.1, 0.55];

fn with_alpha(mut color: [f32; 4], alpha: f32) -> [f32; 4] {
    color[3] = alpha;
    color
}

/// Rebuilds the room ghost when the preview changes.
pub(crate) fn update_room_ghost(
    mut commands: Commands,
    preview: Res<RoomPreview>,
    display: Res<view::WallDisplay>,
    mut meshes: ResMut<Assets<Mesh>>,
    ghost: Single<(Entity, &mut Visibility), With<RoomGhost>>,
) {
    if !preview.is_changed() && !display.is_changed() {
        return;
    }
    let (entity, mut visibility) = ghost.into_inner();
    let mut mesh = MeshBuilder::default();
    let tint = linear((preview.color[0], preview.color[1], preview.color[2]));
    let failed = preview.error.is_some();
    for (tile, mark) in &preview.tiles {
        let color = match mark {
            TileMark::Valid if failed => with_alpha(tint, 0.3),
            TileMark::Valid => with_alpha(tint, 0.62),
            TileMark::Invalid => INVALID,
            TileMark::Remove => REMOVE,
            TileMark::Unchanged => with_alpha(tint, 0.18),
        };
        let y = level_floor_y(tile.level) + FLOOR_TOP + 0.03;
        mesh.cuboid(
            Vec3::new(tile.x as f32 + 0.03, y, tile.z as f32 + 0.03),
            Vec3::new(tile.x as f32 + 0.97, y + 0.02, tile.z as f32 + 0.97),
            color,
            Faces::NO_BOTTOM,
        );
    }
    if let Some(rect) = preview.rect
        && !preview.tiles.is_empty()
    {
        let edge = if failed {
            INVALID
        } else {
            with_alpha(tint, 0.95)
        };
        outline(&mut mesh, rect, edge);
    }
    for (edge, ok) in &preview.walls {
        let color = if *ok { with_alpha(tint, 0.35) } else { INVALID };
        wall_segment(
            &mut mesh, *edge, Some(*edge) == preview.door, display.height(), color,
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

/// Doorways show their two jambs and lintel even over an existing solid wall.
pub(super) fn wall_segment(
    mesh: &mut MeshBuilder,
    edge: Edge,
    door: bool,
    height: f32,
    color: [f32; 4],
) {
    let half = WALL_THICKNESS * 0.5 + 0.02;
    let (a, b) = (edge.start().world(), edge.end().world());
    let min = a - Vec3::new(half, 0.0, half);
    let max = b + Vec3::new(half, height + 0.05, half);
    if door {
        let span = (b - a) * 0.95;
        let lintel_y = min.y + height * 0.73;
        let jamb_top = max.with_y(lintel_y);
        mesh.cuboid(min, jamb_top - span, color, Faces::NO_BOTTOM);
        mesh.cuboid(min + span, jamb_top, color, Faces::NO_BOTTOM);
        mesh.cuboid(min.with_y(lintel_y), max, color, Faces::NO_BOTTOM);
    } else {
        mesh.cuboid(min, max, color, Faces::NO_BOTTOM);
    }
}

/// A thin raised border round `rect`.
fn outline(mesh: &mut MeshBuilder, rect: TileRect, color: [f32; 4]) {
    let y = level_floor_y(rect.level) + FLOOR_TOP + 0.03;
    let (x0, z0) = (rect.min_x as f32, rect.min_z as f32);
    let (x1, z1) = (rect.max_x as f32 + 1.0, rect.max_z as f32 + 1.0);
    let w = 0.07;
    for (min, max) in [
        (Vec3::new(x0, y, z0), Vec3::new(x1, y + 0.06, z0 + w)),
        (Vec3::new(x0, y, z1 - w), Vec3::new(x1, y + 0.06, z1)),
        (Vec3::new(x0, y, z0), Vec3::new(x0 + w, y + 0.06, z1)),
        (Vec3::new(x1 - w, y, z0), Vec3::new(x1, y + 0.06, z1)),
    ] {
        mesh.cuboid(min, max, color, Faces::NO_BOTTOM);
    }
}

/// Tells the floor tint which room is selected and whether the room tool
/// is out, so rooms show stronger then.
pub(crate) fn update_room_highlight(
    active: Res<ActiveTool>,
    selection: Res<Selection>,
    rooms: Query<&Room>,
    mut highlight: ResMut<view::rooms::RoomHighlight>,
) {
    let selected = selection
        .entity
        .and_then(|entity| rooms.get(entity).ok())
        .map(|room| room.id);
    let next = view::rooms::RoomHighlight {
        tool: active.tool == Tool::Rooms,
        selected,
    };
    highlight.set_if_neq(next);
}
