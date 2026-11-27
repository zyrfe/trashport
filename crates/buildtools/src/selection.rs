//! Selecting things with the Select tool: click an object, ship or peon to
//! select it, or the floor of a room to select the room; click empty ground
//! or press Esc to clear. The UI shows an inspector for whatever
//! [`Selection`] holds. A selected room stays selected while other tools
//! are used, so it can be furnished with its checklist in view.

use bevy::prelude::*;
use camera::{CursorOnPlane, LevelMember, PointerOverUi, ViewLevel};
use protocol::coords::TilePos;
use protocol::rooms::Room;
use rooms::RoomMap;
use view::{PickKind, Pickable3d};

use crate::{ActiveTool, Gesture};

/// What the player has selected.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub entity: Option<Entity>,
}

impl Selection {
    pub fn is(&self, entity: Entity) -> bool {
        self.entity == Some(entity)
    }
}

/// Small things are hard to click, so a peon wins over a larger thing behind
/// it when the hits are this close, in metres along the ray.
const PEON_PREFERENCE: f32 = 2.5;

/// The entity a ray hits first, preferring peons a little.
pub fn pick(
    ray: Ray3d,
    view_level: u8,
    candidates: impl IntoIterator<Item = (Entity, Transform, Pickable3d, Option<u8>, bool)>,
) -> Option<Entity> {
    candidates
        .into_iter()
        .filter(|(_, _, _, level, visible)| *visible && level.is_none_or(|l| l <= view_level))
        .filter_map(|(entity, transform, pickable, _, _)| {
            let distance = pickable.hit(&transform, ray)?;
            let score = match pickable.kind {
                PickKind::Peon => distance - PEON_PREFERENCE,
                PickKind::Ship | PickKind::Object => distance,
            };
            Some((entity, score))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(entity, _)| entity)
}

/// Left-click to inspect with Select or while browsing the Objects palette empty-handed.
pub(crate) fn click_to_select(
    cursor: Res<CursorOnPlane>,
    over_ui: Res<PointerOverUi>,
    buttons: Res<ButtonInput<MouseButton>>,
    active: Res<ActiveTool>,
    view: Option<Res<ViewLevel>>,
    map: Option<Res<RoomMap>>,
    rooms: Query<(Entity, &Room)>,
    pickables: Query<(
        Entity,
        &Transform,
        &Pickable3d,
        Option<&LevelMember>,
        Option<&Visibility>,
    )>,
    mut selection: ResMut<Selection>,
) {
    if !active.can_inspect() || over_ui.0 || !buttons.just_pressed(MouseButton::Left) {
        return;
    }
    let Some(ray) = cursor.ray else { return };
    let level = view.map_or(cursor.level, |view| view.current);
    let hit = pick(
        ray,
        level,
        pickables
            .iter()
            .map(|(entity, transform, pickable, member, visibility)| {
                (
                    entity,
                    *transform,
                    *pickable,
                    member.map(|m| m.0),
                    visibility != Some(&Visibility::Hidden),
                )
            }),
    );
    // Nothing standing there: the room whose floor it is, if any.
    let hit = hit.or_else(|| {
        let point = cursor.point?;
        let room = map?.at(TilePos::from_world(point, cursor.level))?;
        rooms
            .iter()
            .find(|(_, r)| r.id == room)
            .map(|(entity, _)| entity)
    });
    selection.set_if_neq(Selection { entity: hit });
}

/// Esc clears the selection before it does anything else; see `tool_hotkeys`.
pub(crate) fn escape_clears_selection(
    keys: &ButtonInput<KeyCode>,
    gesture: &Gesture,
    selection: &mut Selection,
) -> bool {
    if keys.just_pressed(KeyCode::Escape) && *gesture == Gesture::Idle && selection.entity.is_some()
    {
        selection.entity = None;
        return true;
    }
    false
}

/// Forgets a selected entity that has gone (a ship that left), and clears
/// the selection when a building tool is picked, unless it is a room.
pub(crate) fn drop_stale_selection(
    active: Res<ActiveTool>,
    exists: Query<()>,
    rooms: Query<(), With<Room>>,
    mut selection: ResMut<Selection>,
) {
    let gone = selection
        .entity
        .is_some_and(|entity| !exists.contains(entity));
    let room = selection.entity.is_some_and(|entity| rooms.contains(entity));
    if gone
        || (active.is_changed()
            && !active.can_inspect()
            && selection.entity.is_some()
            && !room)
    {
        selection.entity = None;
    }
}

/// Marks the selection on the ground.
pub(crate) fn draw_selection(
    selection: Res<Selection>,
    time: Res<Time<Real>>,
    targets: Query<(&GlobalTransform, &Pickable3d, Option<&Visibility>)>,
    mut gizmos: Gizmos,
) {
    let Some(entity) = selection.entity else {
        return;
    };
    let Ok((transform, pickable, visibility)) = targets.get(entity) else {
        return;
    };
    if visibility == Some(&Visibility::Hidden) {
        return;
    }
    let pulse = 0.75 + 0.25 * (time.elapsed_secs() * 4.0).sin();
    let color = Color::srgba(1.0, 0.82, 0.25, pulse);
    let transform = transform.compute_transform();
    match pickable.kind {
        PickKind::Peon => {
            let at = transform.translation + Vec3::Y * 0.06;
            let radius =
                (pickable.max.x - pickable.min.x).max(pickable.max.z - pickable.min.z) * 0.6;
            let flat = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
            gizmos.circle(Isometry3d::new(at, flat), radius, color);
            gizmos.circle(Isometry3d::new(at, flat), radius + 0.06, color);
        }
        PickKind::Ship | PickKind::Object => {
            let (min, max) = (
                pickable.min - Vec3::splat(0.08),
                pickable.max + Vec3::splat(0.08),
            );
            let y = 0.08;
            let corners = [
                Vec3::new(min.x, y, min.z),
                Vec3::new(max.x, y, min.z),
                Vec3::new(max.x, y, max.z),
                Vec3::new(min.x, y, max.z),
            ]
            .map(|corner| transform.transform_point(corner));
            for i in 0..4 {
                gizmos.line(corners[i], corners[(i + 1) % 4], color);
            }
        }
    }
}
