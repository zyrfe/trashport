//! Drawing ships: the ship's model at its berth, descending over `Landing`
//! and lifting off over `Departing`, timed from the replicated phase ticks
//! against [`SmoothTick`], so it looks right at any game speed and for a
//! client who joins halfway through a landing. Engine flames and a dust
//! cloud show while the ship is near the ground.

use std::f32::consts::TAU;

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use camera::LevelMember;
use content::AssetsRoot;
use protocol::defs::GameData;
use protocol::ships::{Ship, ShipPhase};

use crate::ModelSpawner;
use crate::clock::SmoothTick;
use crate::peons::{entity_phase, level_of};
use crate::picking::{PickKind, Pickable3d};
use crate::sidecars::Sidecars;

/// How far back along its heading a ship is when it first appears, inbound.
pub const INBOUND_DISTANCE: f32 = 320.0;
/// Its height then: a long, low final approach, so a camera looking along
/// it sees the ship coming over the horizon rather than above the frame.
pub const INBOUND_HEIGHT: f32 = 26.0;
/// How far back along its heading a landing begins: the end of the approach.
pub const APPROACH_DISTANCE: f32 = 34.0;
/// Height above the pad where a landing begins.
pub const APPROACH_HEIGHT: f32 = 16.0;
/// A landing ship stops over the pad at this height before settling.
pub const HOVER_HEIGHT: f32 = 5.0;
/// Part of the landing spent gliding in to the hover; the rest settles.
const GLIDE_PART: f32 = 0.6;
/// How far forward a departing ship travels while it climbs.
pub const DEPARTURE_DISTANCE: f32 = 260.0;
/// Height a departing ship reaches by the end of its phase.
pub const DEPARTURE_HEIGHT: f32 = 110.0;

/// The pose of a ship relative to its berth, and how hard its engines burn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShipPose {
    /// Offset from the berth in the ship's own frame: +Z forward, +Y up.
    pub offset: Vec3,
    /// Nose up (positive) or down, radians.
    pub pitch: f32,
    /// Bank, radians.
    pub roll: f32,
    /// Engine glow, 0 to 1.
    pub thrust: f32,
    pub visible: bool,
}

impl ShipPose {
    const PARKED: ShipPose = ShipPose {
        offset: Vec3::ZERO,
        pitch: 0.0,
        roll: 0.0,
        thrust: 0.0,
        visible: true,
    };
}

/// Where a ship is drawn in a phase, `progress` (0..1) through it. `wobble`
/// is a per-ship phase offset and `seconds` a running clock for the sway.
///
/// Inbound, it comes in from far behind its berth on a long, slowing glide,
/// growing as it nears. Landing, it glides on to hover over the pad, then
/// settles. Departing, it lifts, hangs a moment, and accelerates away
/// forward and up. Each phase starts where the last one ended.
pub fn ship_pose(phase: ShipPhase, progress: f32, seconds: f32, wobble: f32) -> ShipPose {
    let t = progress.clamp(0.0, 1.0);
    let s = seconds * 1.7 + wobble * TAU;
    match phase {
        ShipPhase::Inbound => {
            // Slowing all the way in.
            let p = 1.0 - (1.0 - t).powf(1.7);
            let back = INBOUND_DISTANCE + (APPROACH_DISTANCE - INBOUND_DISTANCE) * p;
            let height = INBOUND_HEIGHT + (APPROACH_HEIGHT - INBOUND_HEIGHT) * p;
            ShipPose {
                offset: Vec3::new(
                    (s * 0.6).sin() * 1.2,
                    height + (s * 1.3).sin() * 0.25,
                    -back,
                ),
                pitch: -0.12 + 0.05 * (s * 0.9).sin(),
                roll: 0.09 * s.sin(),
                thrust: 0.5,
                visible: true,
            }
        }
        ShipPhase::Docked => ShipPose::PARKED,
        ShipPhase::Landing => {
            let glide = (t / GLIDE_PART).min(1.0);
            let glide_eased = 1.0 - (1.0 - glide).powi(2);
            let settle = ((t - GLIDE_PART) / (1.0 - GLIDE_PART)).clamp(0.0, 1.0);
            let settle_eased = settle * settle * (3.0 - 2.0 * settle);
            let back = APPROACH_DISTANCE * (1.0 - glide_eased);
            let height = (APPROACH_HEIGHT + (HOVER_HEIGHT - APPROACH_HEIGHT) * glide_eased)
                * (1.0 - settle_eased);
            // Sway that dies away as it settles.
            let sway = (1.0 - t).powf(1.2);
            ShipPose {
                offset: Vec3::new(
                    (s * 0.6).sin() * 1.2 * sway,
                    height + (s * 1.3).sin() * 0.25 * sway,
                    -back,
                ),
                // Nose down on the glide, flaring level over the pad.
                pitch: -0.12 * (1.0 - glide_eased) + 0.05 * (s * 0.9).sin() * sway,
                roll: 0.09 * s.sin() * sway,
                thrust: (0.5 + 0.5 * glide) * (1.0 - t.powf(8.0)),
                visible: true,
            }
        }
        ShipPhase::Departing => {
            // A slow lift to a hover, then it accelerates away: ease-in.
            let lift = HOVER_HEIGHT * (t / 0.25).min(1.0).powf(0.8);
            let away = ((t - 0.3) / 0.7).clamp(0.0, 1.0);
            let climb = (DEPARTURE_HEIGHT - HOVER_HEIGHT) * away.powf(2.0);
            let forward = DEPARTURE_DISTANCE * away.powf(2.6);
            let sway = (t * 4.0).min(1.0) * (1.0 - t);
            ShipPose {
                offset: Vec3::new((s * 0.7).sin() * 0.5 * sway, lift + climb, forward),
                pitch: 0.2 * away.powf(1.3),
                roll: 0.06 * s.sin() * sway,
                thrust: 0.8 + 0.2 * t,
                visible: t < 1.0,
            }
        }
    }
}

/// Client-side drawing state of a ship.
#[derive(Component, Debug)]
pub struct ShipVisual {
    flames: Vec<Entity>,
    dust: Entity,
    wobble: f32,
}

/// Shared meshes and materials for engine flames and dust.
#[derive(Resource)]
pub(crate) struct ShipEffects {
    flame_mesh: Handle<Mesh>,
    flame_material: Handle<StandardMaterial>,
    dust_mesh: Handle<Mesh>,
    dust_material: Handle<StandardMaterial>,
}

impl FromWorld for ShipEffects {
    fn from_world(world: &mut World) -> Self {
        let mut images = world.resource_mut::<Assets<Image>>();
        let soft = images.add(radial_gradient(64));
        let mut meshes = world.resource_mut::<Assets<Mesh>>();
        // A cone pointing down from the hull, tip at -1.
        let flame_mesh = meshes.add(
            Mesh::from(Cone {
                radius: 0.5,
                height: 1.0,
            })
            .rotated_by(Quat::from_rotation_x(std::f32::consts::PI))
            .translated_by(Vec3::Y * -0.5),
        );
        let dust_mesh = meshes.add(
            Mesh::from(Circle::new(1.0))
                .rotated_by(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
        );
        let mut materials = world.resource_mut::<Assets<StandardMaterial>>();
        let flame_material = materials.add(StandardMaterial {
            base_color: Color::srgba(1.0, 0.62, 0.25, 0.85),
            emissive: LinearRgba::rgb(6.0, 2.6, 0.7),
            unlit: true,
            alpha_mode: AlphaMode::Add,
            ..default()
        });
        let dust_material = materials.add(StandardMaterial {
            base_color: Color::srgba(0.97, 0.9, 0.8, 0.95),
            base_color_texture: Some(soft),
            unlit: true,
            alpha_mode: AlphaMode::Blend,
            double_sided: true,
            cull_mode: None,
            ..default()
        });
        Self {
            flame_mesh,
            flame_material,
            dust_mesh,
            dust_material,
        }
    }
}

/// A white disc whose alpha falls off towards the rim.
fn radial_gradient(size: u32) -> Image {
    use bevy::asset::RenderAssetUsages;
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    let mut data = Vec::with_capacity((size * size * 4) as usize);
    let half = size as f32 * 0.5;
    for y in 0..size {
        for x in 0..size {
            let d = Vec2::new(x as f32 + 0.5 - half, y as f32 + 0.5 - half).length() / half;
            let a = (1.0 - d).clamp(0.0, 1.0).powf(1.6);
            data.extend_from_slice(&[255, 255, 255, (a * 255.0) as u8]);
        }
    }
    Image::new(
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

pub(crate) fn add_ship_visual(
    add: On<Add<Ship>>,
    mut commands: Commands,
    ships: Query<&Ship>,
    data: Res<GameData>,
    root: Res<AssetsRoot>,
    effects: Res<ShipEffects>,
    mut sidecars: ResMut<Sidecars>,
    mut models: ModelSpawner,
) {
    let Ok(ship) = ships.get(add.entity) else {
        return;
    };
    let def = data.ship(&ship.def);
    let (min, max) = match def {
        Some(def) => {
            let meta = sidecars.get(&root, &def.meta_path());
            (meta.bounds.min(), meta.bounds.max())
        }
        None => (Vec3::new(-3.0, 0.0, -4.5), Vec3::new(3.0, 4.0, 4.5)),
    };
    let wobble = entity_phase(add.entity);
    let mut flames = Vec::new();
    // Two engines, in the side nacelles towards the back.
    let width = (max.x - min.x).max(2.0);
    let length = (max.z - min.z).max(2.0);
    for side in [-1.0, 1.0] {
        let at = Vec3::new(
            (min.x + max.x) * 0.5 + side * width * 0.34,
            0.9,
            (min.z + max.z) * 0.5 - length * 0.12,
        );
        flames.push(
            commands
                .spawn((
                    Mesh3d(effects.flame_mesh.clone()),
                    MeshMaterial3d(effects.flame_material.clone()),
                    Transform::from_translation(at).with_scale(Vec3::ZERO),
                    Visibility::Hidden,
                    NotShadowCaster,
                    ChildOf(add.entity),
                ))
                .id(),
        );
    }
    let dust = commands
        .spawn((
            Mesh3d(effects.dust_mesh.clone()),
            MeshMaterial3d(effects.dust_material.clone()),
            Transform::from_scale(Vec3::ZERO),
            Visibility::Hidden,
            NotShadowCaster,
            ChildOf(add.entity),
        ))
        .id();
    commands.entity(add.entity).insert((
        Transform::from_translation(ship.berth).with_rotation(Quat::from_rotation_y(ship.yaw)),
        Visibility::default(),
        LevelMember(level_of(ship.berth.y)),
        Pickable3d::new(min, max, PickKind::Ship),
        ShipVisual {
            flames,
            dust,
            wobble,
        },
    ));
    let size = (max - min).max(Vec3::splat(1.0));
    match def {
        Some(def) => models.attach(&mut commands, add.entity, &def.model_path(), &def.id, size),
        None => {
            warn!("no ship definition `{}`", ship.def);
            models.attach(
                &mut commands,
                add.entity,
                "models/ships/missing.glb",
                &ship.def,
                size,
            );
        }
    }
}

/// Places every ship for the current smooth tick.
pub(crate) fn fly_ships(
    tick: Res<SmoothTick>,
    time: Res<Time<crate::clock::AnimationTime>>,
    mut ships: Query<(Entity, &Ship, &ShipVisual, &mut Pickable3d)>,
    children: Query<&Children>,
    mut transforms: Query<&mut Transform>,
    mut visibilities: Query<&mut Visibility>,
) {
    let seconds = time.elapsed_secs();
    for (entity, ship, visual, mut pickable) in &mut ships {
        let progress = ship.phase_progress(tick.tick);
        let pose = ship_pose(ship.phase, progress, seconds, visual.wobble);
        let facing = Quat::from_rotation_y(ship.yaw);
        let ship_transform = Transform::from_translation(ship.berth + facing * pose.offset)
            .with_rotation(
                facing * Quat::from_rotation_x(-pose.pitch) * Quat::from_rotation_z(pose.roll),
            );
        if pickable.enabled != pose.visible {
            pickable.enabled = pose.visible;
        }
        // The root's visibility belongs to the level view; hide the parts.
        let shown = if pose.visible {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        for child in children.get(entity).into_iter().flatten() {
            if let Ok(mut visibility) = visibilities.get_mut(*child) {
                visibility.set_if_neq(shown);
            }
        }
        if let Ok(mut transform) = transforms.get_mut(entity) {
            transform.set_if_neq(ship_transform);
        }
        // Flames flicker with thrust.
        let flicker = 1.0 + 0.12 * (seconds * 37.0 + visual.wobble * 9.0).sin();
        let flame_length = pose.thrust * 2.6 * flicker;
        for &flame in &visual.flames {
            if let Ok(mut transform) = transforms.get_mut(flame) {
                let width = if pose.thrust > 0.01 {
                    0.8 + 0.4 * pose.thrust
                } else {
                    0.0
                };
                transform.scale = Vec3::new(width, flame_length.max(0.0), width);
            }
        }
        // Dust on the ground under the ship, strongest when the engines are
        // close to it. Placed in world space, then made relative to the ship.
        let height = pose.offset.y;
        let near_ground = (1.0 - height / 24.0).clamp(0.0, 1.0);
        let strength = pose.thrust * near_ground;
        if let Ok(mut transform) = transforms.get_mut(visual.dust) {
            let radius = if strength > 0.01 {
                4.0 + 5.0 * strength + (1.0 - near_ground) * 3.0
            } else {
                0.0
            };
            let ground = ship.berth + facing * Vec3::new(pose.offset.x, 0.08, pose.offset.z);
            let world = Transform::from_translation(ground)
                .with_rotation(Quat::from_rotation_y(seconds * 0.3 + visual.wobble * TAU))
                .with_scale(Vec3::new(radius, 1.0, radius));
            let local = ship_transform.compute_affine().inverse() * world.compute_affine();
            *transform = Transform::from_matrix(Mat4::from(local));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn landing_descends_onto_the_berth() {
        let start = ship_pose(ShipPhase::Landing, 0.0, 0.0, 0.0);
        let middle = ship_pose(ShipPhase::Landing, 0.5, 0.0, 0.0);
        let end = ship_pose(ShipPhase::Landing, 1.0, 0.0, 0.0);
        assert!(start.offset.y > 10.0);
        assert!(middle.offset.y < start.offset.y && middle.offset.y > 0.0);
        assert!(end.offset.length() < 1e-3);
        assert!(start.visible && end.visible);
        // It hovers over the pad before settling.
        let hover = ship_pose(ShipPhase::Landing, GLIDE_PART, 0.0, 0.0);
        assert!(hover.offset.z.abs() < 0.5 && (hover.offset.y - HOVER_HEIGHT).abs() < 0.5);
    }

    #[test]
    fn inbound_ships_approach_and_meet_the_landing() {
        let far = ship_pose(ShipPhase::Inbound, 0.0, 1.0, 0.3);
        let near = ship_pose(ShipPhase::Inbound, 0.8, 1.0, 0.3);
        assert!(far.visible && near.visible);
        assert!(-far.offset.z > 300.0 && far.offset.y > APPROACH_HEIGHT);
        assert!(-near.offset.z < -far.offset.z && near.offset.y < far.offset.y);
        // No jump between phases.
        let end = ship_pose(ShipPhase::Inbound, 1.0, 1.0, 0.3);
        let landing = ship_pose(ShipPhase::Landing, 0.0, 1.0, 0.3);
        assert!(end.offset.distance(landing.offset) < 1e-3);
        assert!((end.thrust - landing.thrust).abs() < 1e-3);
    }

    #[test]
    fn departure_accelerates_away() {
        let early = ship_pose(ShipPhase::Departing, 0.2, 0.0, 0.0);
        let late = ship_pose(ShipPhase::Departing, 0.9, 0.0, 0.0);
        assert!(early.offset.y > 0.0 && early.offset.y <= HOVER_HEIGHT + 0.5);
        assert!(late.offset.y > 50.0 && late.offset.z > 50.0);
        assert!(!ship_pose(ShipPhase::Departing, 1.0, 0.0, 0.0).visible);
        assert_eq!(
            ship_pose(ShipPhase::Docked, 0.5, 3.0, 0.2),
            ShipPose::PARKED
        );
    }
}
