//! What the mess looks like on things: a role badge over every staff member
//! (with a spinning gear and a progress bar while they work, and a scrubbing
//! sway on the character), a marker and a heap over full bins, and broken
//! objects marked out of order with smoke and sparks.

use std::collections::HashMap;
use std::f32::consts::TAU;

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use protocol::grime::Bin;
use protocol::jobs::{JobKind, StaffRole};
use protocol::peons::{Activity, PeonStatus, StaffMember, StaffState};
use protocol::wear::OutOfOrder;

use crate::clock::SmoothTick;
use crate::labels::{AnchorOffset, WorldAnchor, font};
use crate::objects::ModelVisual;
use crate::peons::{PeonVisual, entity_phase};
use crate::picking::Pickable3d;

/// A role's badge colour.
pub fn role_color(role: StaffRole) -> Color {
    match role {
        StaffRole::Janitor => Color::srgb(0.16, 0.62, 0.62),
        StaffRole::Technician => Color::srgb(0.9, 0.5, 0.12),
        StaffRole::Clerk => Color::srgb(0.58, 0.36, 0.78),
        StaffRole::Cook => Color::srgb(0.82, 0.24, 0.22),
        StaffRole::Researcher => Color::srgb(0.46, 0.66, 0.36),
    }
}

/// A role's badge glyph.
pub fn role_glyph(role: StaffRole) -> &'static str {
    match role {
        StaffRole::Janitor => "\u{1F9F9}",
        StaffRole::Technician => "\u{1F527}",
        StaffRole::Clerk => "\u{1F6CE}",
        StaffRole::Cook => "\u{1F373}",
        StaffRole::Researcher => "\u{1F52C}",
    }
}

/// About how long a job takes, in game seconds at 1x, for the progress bar.
/// The server does not send progress (`StaffMember` has no progress field
/// in this pass); this matches the usual work amounts.
pub fn expected_work_seconds(kind: Option<JobKind>) -> f32 {
    match kind {
        Some(JobKind::CleanTile) => 4.5,
        Some(JobKind::EmptyBin) => 2.5,
        Some(JobKind::Repair) => 9.0,
        Some(JobKind::ClearNest) => 6.0,
        Some(JobKind::Build) => 4.0,
        None => 4.0,
    }
}

/// The badge over one staff member.
#[derive(Component)]
pub(crate) struct StaffBadge {
    gear: Entity,
    progress: Entity,
    progress_fill: Entity,
    rim: Entity,
    /// Smooth tick when the current job's work began.
    working_since: Option<f64>,
}

#[derive(Resource, Default)]
pub(crate) struct StaffBadges(HashMap<Entity, Entity>);

/// Gives every staff member a badge, and keeps it in step with their work.
pub(crate) fn update_staff_badges(
    mut commands: Commands,
    time: Res<Time<crate::clock::AnimationTime>>,
    tick: Res<SmoothTick>,
    staff: Query<(Entity, &StaffMember, Option<&PeonStatus>, &PeonVisual)>,
    mut badges: ResMut<StaffBadges>,
    mut states: Query<&mut StaffBadge>,
    mut nodes: Query<(&mut Node, Option<&mut UiTransform>)>,
    mut borders: Query<&mut BorderColor>,
) {
    // Badges of staff that went away.
    badges.0.retain(|peon, badge| {
        if staff.contains(*peon) {
            return true;
        }
        commands.entity(*badge).despawn();
        false
    });
    let seconds = time.elapsed_secs();
    for (peon, member, status, visual) in &staff {
        let badge = match badges.0.get(&peon) {
            Some(badge) => *badge,
            None => {
                let badge = spawn_badge(&mut commands, peon, member.role, visual.head_height);
                badges.0.insert(peon, badge);
                continue;
            }
        };
        let Ok(mut state) = states.get_mut(badge) else {
            continue;
        };
        // Clerks and cooks serve all day: no job to show progress for.
        let working = !member.role.works_in_rooms()
            && (member.state == StaffState::Working
                || status.is_some_and(|s| s.activity == Activity::Working));
        match (working, state.working_since) {
            (true, None) => state.working_since = Some(tick.tick),
            (false, Some(_)) => state.working_since = None,
            _ => {}
        }
        let progress = state.working_since.map(|since| {
            let elapsed = ((tick.tick - since) / protocol::clock::TICKS_PER_SECOND) as f32;
            (elapsed / expected_work_seconds(member.job)).clamp(0.02, 0.95)
        });
        let display = if progress.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        // Janitors and technicians wear their role as a hat: their badge
        // shows only while they work or go unpaid.
        let badge = member.role.works_in_rooms()
            || progress.is_some()
            || member.state == StaffState::Unpaid;
        if let Ok((mut node, _)) = nodes.get_mut(state.rim) {
            let wanted = if badge { Display::Flex } else { Display::None };
            if node.display != wanted {
                node.display = wanted;
            }
        }
        if let Ok((mut node, _)) = nodes.get_mut(state.gear)
            && node.display != display
        {
            node.display = display;
        }
        if let Ok((mut node, _)) = nodes.get_mut(state.progress)
            && node.display != display
        {
            node.display = display;
        }
        if let Some(progress) = progress {
            if let Ok((mut node, _)) = nodes.get_mut(state.progress_fill) {
                let width = percent(progress * 100.0);
                if node.width != width {
                    node.width = width;
                }
            }
            if let Ok((_, Some(mut transform))) = nodes.get_mut(state.gear) {
                transform.rotation = Rot2::radians(seconds * 4.0);
            }
        }
        // The rim pulses while working, and goes red when unpaid.
        let rim = match member.state {
            StaffState::Unpaid => Color::srgb(0.95, 0.2, 0.15),
            _ if progress.is_some() => {
                let pulse = 0.5 + 0.5 * (seconds * 6.0).sin();
                Color::srgb(1.0, 0.85 + 0.15 * pulse, 0.3 + 0.5 * pulse)
            }
            _ => Color::WHITE,
        };
        if let Ok(mut border) = borders.get_mut(state.rim) {
            border.set_all(rim);
        }
    }
}

fn spawn_badge(commands: &mut Commands, peon: Entity, role: StaffRole, head: f32) -> Entity {
    let glyph = commands
        .spawn((
            Text::new(role_glyph(role)),
            font(19.0, 400),
            TextColor(Color::WHITE),
            Pickable::IGNORE,
        ))
        .id();
    let rim = commands
        .spawn((
            Node {
                width: px(34),
                height: px(34),
                border: UiRect::all(px(2.5)),
                border_radius: BorderRadius::MAX,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(role_color(role)),
            BorderColor::all(Color::WHITE),
            Pickable::IGNORE,
        ))
        .add_child(glyph)
        .id();
    let gear = commands
        .spawn((
            Text::new("\u{2699}"),
            font(17.0, 700),
            TextColor(Color::srgb(1.0, 0.9, 0.5)),
            Node {
                display: Display::None,
                ..default()
            },
            UiTransform::IDENTITY,
            Pickable::IGNORE,
        ))
        .id();
    let top = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: px(2),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .add_children(&[rim, gear])
        .id();
    let progress_fill = commands
        .spawn((
            Node {
                width: percent(0),
                height: percent(100),
                border_radius: BorderRadius::all(px(3)),
                ..default()
            },
            BackgroundColor(Color::srgb(0.45, 0.9, 0.5)),
            Pickable::IGNORE,
        ))
        .id();
    let progress = commands
        .spawn((
            Node {
                width: px(40),
                height: px(7),
                margin: UiRect::top(px(2)),
                border_radius: BorderRadius::all(px(3)),
                overflow: Overflow::clip(),
                display: Display::None,
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6)),
            Pickable::IGNORE,
        ))
        .add_child(progress_fill)
        .id();
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                ..default()
            },
            WorldAnchor {
                target: peon,
                height: head + 0.1,
            },
            // Beside the head, leaving the space above it for thoughts.
            AnchorOffset(Vec2::new(-34.0, 6.0)),
            GlobalZIndex(-12),
            Visibility::Hidden,
            Pickable::IGNORE,
            StaffBadge {
                gear,
                progress,
                progress_fill,
                rim,
                working_since: None,
            },
        ))
        .add_children(&[top, progress])
        .id()
}

/// Staff at work sway as they scrub and tinker, when their model has no
/// `Work` animation to play instead.
pub(crate) fn sway_working_staff(
    time: Res<Time<crate::clock::AnimationTime>>,
    library: Res<crate::CharacterLibrary>,
    staff: Query<(Entity, &PeonStatus, &Children), With<StaffMember>>,
    rigs: Query<&crate::CharacterRig>,
    mut visuals: Query<&mut Transform, With<ModelVisual>>,
) {
    let seconds = time.elapsed_secs();
    for (entity, status, children) in &staff {
        let animated = children.iter().any(|child| {
            rigs.get(child)
                .ok()
                .and_then(|rig| library.clips(&rig.model))
                .is_some_and(|clips| clips.work.is_some())
        });
        let working = status.activity == Activity::Working && !animated;
        let phase = entity_phase(entity) * TAU;
        let wanted = if working {
            let s = seconds * 7.0 + phase;
            Transform::from_rotation(
                Quat::from_rotation_y(s.sin() * 0.35) * Quat::from_rotation_x(0.12 + 0.05 * (s * 2.0).sin()),
            )
        } else {
            Transform::IDENTITY
        };
        for child in children {
            if let Ok(mut transform) = visuals.get_mut(*child) {
                transform.set_if_neq(wanted);
            }
        }
    }
}

/// A marker over an object: out of order, or a full bin.
#[derive(Component)]
pub(crate) struct ObjectMarker;

/// Markers and effects on objects, by object.
#[derive(Resource, Default)]
pub(crate) struct ObjectMarkers {
    broken: HashMap<Entity, (Entity, BrokenEffects)>,
    full_bins: HashMap<Entity, (Entity, Entity)>,
}

pub(crate) struct BrokenEffects {
    puffs: Vec<Entity>,
    sparks: Vec<Entity>,
    top: f32,
}

/// Shared meshes and materials for smoke, sparks and heaps.
#[derive(Resource)]
pub(crate) struct MessEffects {
    puff_mesh: Handle<Mesh>,
    puff_material: Handle<StandardMaterial>,
    spark_mesh: Handle<Mesh>,
    spark_material: Handle<StandardMaterial>,
    heap_mesh: Handle<Mesh>,
    heap_materials: [Handle<StandardMaterial>; 3],
}

impl FromWorld for MessEffects {
    fn from_world(world: &mut World) -> Self {
        let mut meshes = world.resource_mut::<Assets<Mesh>>();
        let puff_mesh = meshes.add(Sphere::new(0.5).mesh().ico(2).unwrap());
        let spark_mesh = meshes.add(Cuboid::new(0.05, 0.05, 0.05));
        let heap_mesh = meshes.add(Cuboid::new(0.16, 0.08, 0.12));
        let mut materials = world.resource_mut::<Assets<StandardMaterial>>();
        let puff_material = materials.add(StandardMaterial {
            base_color: Color::srgba(0.3, 0.29, 0.28, 0.55),
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: 1.0,
            ..default()
        });
        let spark_material = materials.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.85, 0.35),
            emissive: LinearRgba::rgb(12.0, 7.0, 1.5),
            unlit: true,
            ..default()
        });
        let heap_materials = [
            Color::srgb(0.92, 0.9, 0.82),
            Color::srgb(0.78, 0.16, 0.12),
            Color::srgb(0.55, 0.4, 0.24),
        ]
        .map(|color| {
            materials.add(StandardMaterial {
                base_color: color,
                perceptual_roughness: 0.8,
                ..default()
            })
        });
        Self {
            puff_mesh,
            puff_material,
            spark_mesh,
            spark_material,
            heap_mesh,
            heap_materials,
        }
    }
}

fn marker(commands: &mut Commands, target: Entity, height: f32, label: &str, background: Color) -> Entity {
    let text = commands
        .spawn((
            Text::new(label),
            font(14.0, 800),
            TextColor(Color::WHITE),
            Pickable::IGNORE,
        ))
        .id();
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                padding: UiRect::axes(px(8), px(3)),
                border: UiRect::all(px(2)),
                border_radius: BorderRadius::all(px(6)),
                ..default()
            },
            BackgroundColor(background),
            BorderColor::all(Color::srgb(1.0, 0.9, 0.7)),
            WorldAnchor { target, height },
            GlobalZIndex(-11),
            Visibility::Hidden,
            Pickable::IGNORE,
            ObjectMarker,
        ))
        .add_child(text)
        .id()
}

/// Marks broken objects and full bins, and removes the marks when fixed or
/// emptied.
pub(crate) fn update_object_markers(
    mut commands: Commands,
    effects: Res<MessEffects>,
    broken: Query<(Entity, Option<&Pickable3d>), With<OutOfOrder>>,
    bins: Query<(Entity, &Bin, Option<&Pickable3d>)>,
    exists: Query<()>,
    mut markers: ResMut<ObjectMarkers>,
) {
    let markers = &mut *markers;
    // Out of order.
    for (object, pickable) in &broken {
        if markers.broken.contains_key(&object) {
            continue;
        }
        let top = pickable.map_or(1.2, |p| p.max.y);
        let label = marker(
            &mut commands,
            object,
            top + 0.9,
            "\u{26A0} OUT OF ORDER",
            Color::srgba(0.78, 0.12, 0.08, 0.95),
        );
        let mut puffs = Vec::new();
        for _ in 0..3 {
            puffs.push(
                commands
                    .spawn((
                        Mesh3d(effects.puff_mesh.clone()),
                        MeshMaterial3d(effects.puff_material.clone()),
                        Transform::from_xyz(0.0, top, 0.0).with_scale(Vec3::ZERO),
                        NotShadowCaster,
                        ChildOf(object),
                    ))
                    .id(),
            );
        }
        let mut sparks = Vec::new();
        for _ in 0..4 {
            sparks.push(
                commands
                    .spawn((
                        Mesh3d(effects.spark_mesh.clone()),
                        MeshMaterial3d(effects.spark_material.clone()),
                        Transform::from_xyz(0.0, top, 0.0).with_scale(Vec3::ZERO),
                        NotShadowCaster,
                        ChildOf(object),
                    ))
                    .id(),
            );
        }
        markers
            .broken
            .insert(object, (label, BrokenEffects { puffs, sparks, top }));
    }
    markers.broken.retain(|object, (label, fx)| {
        if broken.contains(*object) {
            return true;
        }
        commands.entity(*label).despawn();
        if exists.contains(*object) {
            for entity in fx.puffs.iter().chain(&fx.sparks) {
                commands.entity(*entity).despawn();
            }
        }
        false
    });
    // Full bins: a marker and a heap on the lid.
    for (object, bin, pickable) in &bins {
        let full = bin.is_full();
        match (full, markers.full_bins.get(&object)) {
            (true, None) => {
                let top = pickable.map_or(0.9, |p| p.max.y);
                let label = marker(
                    &mut commands,
                    object,
                    top + 0.45,
                    "\u{1F5D1} FULL",
                    Color::srgba(0.62, 0.4, 0.06, 0.95),
                );
                let heap = commands
                    .spawn((
                        Transform::from_xyz(0.0, top - 0.02, 0.0),
                        Visibility::default(),
                        ChildOf(object),
                    ))
                    .id();
                for i in 0..7u32 {
                    let a = i as f32 * 2.4;
                    let r = if i == 0 { 0.0 } else { 0.18 };
                    commands.spawn((
                        Mesh3d(effects.heap_mesh.clone()),
                        MeshMaterial3d(effects.heap_materials[i as usize % 3].clone()),
                        Transform::from_xyz(a.cos() * r, 0.03 + 0.06 * (i % 3) as f32, a.sin() * r)
                            .with_rotation(Quat::from_euler(EulerRot::YXZ, a, 0.3 * a.sin(), 0.4 * a.cos())),
                        NotShadowCaster,
                        ChildOf(heap),
                    ));
                }
                markers.full_bins.insert(object, (label, heap));
            }
            (false, Some(&(label, heap))) => {
                commands.entity(label).despawn();
                commands.entity(heap).despawn();
                markers.full_bins.remove(&object);
            }
            _ => {}
        }
    }
    markers.full_bins.retain(|object, (label, _)| {
        if bins.contains(*object) {
            return true;
        }
        commands.entity(*label).despawn();
        false
    });
}

/// Smoke rising and sparks flashing from broken objects.
pub(crate) fn animate_breakdowns(
    time: Res<Time<crate::clock::AnimationTime>>,
    markers: Res<ObjectMarkers>,
    mut transforms: Query<&mut Transform>,
) {
    let seconds = time.elapsed_secs();
    for (object, (_, fx)) in &markers.broken {
        let phase = entity_phase(*object) * 10.0;
        for (i, puff) in fx.puffs.iter().enumerate() {
            let cycle = 2.4;
            let t = ((seconds + phase + i as f32 * cycle / 3.0) % cycle) / cycle;
            let size = (0.12 + 0.45 * t) * (1.0 - t.powf(3.0));
            let drift = Vec3::new((t * 5.0 + i as f32).sin() * 0.15, t * 1.4, (t * 3.0).cos() * 0.1);
            if let Ok(mut transform) = transforms.get_mut(*puff) {
                *transform = Transform::from_translation(Vec3::new(0.0, fx.top, 0.0) + drift)
                    .with_scale(Vec3::splat(size.max(0.0)));
            }
        }
        for (i, spark) in fx.sparks.iter().enumerate() {
            // A burst every 1.3 seconds; each spark flies out for a moment.
            let burst = ((seconds + phase * 0.7) / 1.3).floor();
            let t = ((seconds + phase * 0.7) % 1.3) / 0.25;
            let seed = (burst as i32).wrapping_mul(31).wrapping_add(i as i32 * 7) as f32;
            let dir = Vec3::new(seed.sin(), 0.8 + 0.4 * (seed * 1.7).cos().abs(), (seed * 2.3).cos())
                .normalize();
            let shown = t < 1.0;
            if let Ok(mut transform) = transforms.get_mut(*spark) {
                *transform = if shown {
                    Transform::from_translation(Vec3::new(0.0, fx.top - 0.1, 0.0) + dir * t * 0.5)
                        .with_scale(Vec3::splat(1.0 - t * 0.6))
                } else {
                    Transform::from_scale(Vec3::ZERO)
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_look_different() {
        assert_ne!(role_glyph(StaffRole::Janitor), role_glyph(StaffRole::Technician));
        assert_ne!(role_color(StaffRole::Janitor), role_color(StaffRole::Technician));
        assert!(expected_work_seconds(Some(JobKind::Repair)) > expected_work_seconds(Some(JobKind::EmptyBin)));
    }
}
