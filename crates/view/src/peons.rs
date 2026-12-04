//! Drawing peons: their species' character at the replicated position,
//! glided smoothly between updates, turned to face where they walk, playing
//! `Walk` or `Idle`.
//!
//! A peon with an [`Occupying`] marker is drawn on that socket of that
//! object instead: at the socket's height and facing when seated, playing
//! `Sit` or `Eat`; standing at a post (a clerk behind a counter, a cook at
//! the grill) playing `Work`. Staff at a job play `Work` too.
//!
//! Passengers look like crew; a faint ring under their feet tells them
//! apart, drawn with one shared mesh and material so hundreds batch.

use std::f32::consts::{PI, TAU};

use bevy::prelude::*;
use camera::LevelMember;
use content::AssetsRoot;
use protocol::clock::GameClock;
use protocol::coords::LEVEL_HEIGHT;
use protocol::defs::GameData;
use content::ModelMetas;
use protocol::build::PlacedObject;
use protocol::peons::{Activity, Occupying, Peon, PeonMotion, PeonRole, PeonStatus};

use crate::characters::{Action, Gait};
use crate::hats::CharacterOutfit;
use crate::picking::{PickKind, Pickable3d};
use crate::sidecars::Sidecars;
use crate::{ModelSpawner, placeholder_color};

/// Farther than this between updates is a teleport, not a walk.
const SNAP_DISTANCE: f32 = 6.0;
/// How quickly a peon turns, in radians per second at most.
const TURN_RATE: f32 = 9.0;

/// Client-side smoothing state of a drawn peon.
#[derive(Component, Debug, Default)]
pub struct PeonVisual {
    from: Vec3,
    to: Vec3,
    elapsed: f32,
    duration: f32,
    initialized: bool,
    yaw: f32,
    /// Height of the head above the feet, for thought bubbles.
    pub head_height: f32,
}

impl PeonVisual {
    /// Whether the peon is still gliding towards its last known position.
    pub fn gliding(&self) -> bool {
        self.elapsed < self.duration
    }
}

/// A stable 0..1 number per entity, to spread animation phases.
pub fn entity_phase(entity: Entity) -> f32 {
    let mut h = entity.to_bits().wrapping_mul(0x9e37_79b9_7f4a_7c15);
    h ^= h >> 29;
    (h % 1000) as f32 / 1000.0
}

pub fn level_of(y: f32) -> u8 {
    (y / LEVEL_HEIGHT + 0.25).floor().max(0.0) as u8
}

/// The level a peon is drawn with. On stairs, between two levels, it counts
/// as the lower one until it arrives at the top, so it shows whenever
/// either level is shown.
pub fn peon_level(y: f32) -> u8 {
    ((y + 0.05) / LEVEL_HEIGHT).floor().max(0.0) as u8
}

/// The ring under every passenger's feet, shared by all of them.
#[derive(Resource)]
pub struct PassengerRing {
    pub mesh: Handle<Mesh>,
    pub material: Handle<StandardMaterial>,
}

impl FromWorld for PassengerRing {
    fn from_world(world: &mut World) -> Self {
        let mesh = world
            .resource_mut::<Assets<Mesh>>()
            .add(Annulus::new(0.28, 0.4).mesh().resolution(24));
        let material = world
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial {
                base_color: Color::srgb(0.2, 0.7, 0.95),
                emissive: LinearRgba::rgb(0.1, 0.5, 0.9),
                perceptual_roughness: 0.9,
                ..default()
            });
        Self { mesh, material }
    }
}

pub(crate) fn add_peon_visual(
    add: On<Add<Peon>>,
    mut commands: Commands,
    peons: Query<(&Peon, Option<&PeonMotion>)>,
    data: Res<GameData>,
    root: Res<AssetsRoot>,
    ring: Res<PassengerRing>,
    mut sidecars: ResMut<Sidecars>,
    mut models: ModelSpawner,
) {
    let Ok((peon, motion)) = peons.get(add.entity) else {
        return;
    };
    let pos = motion.map_or(Vec3::ZERO, |m| m.pos);
    let heading = motion.map_or(0.0, |m| m.heading);
    let species = data.species(&peon.species);
    let (min, max) = match species {
        Some(species) => {
            let meta = sidecars.get(&root, &species.meta_path());
            (meta.bounds.min(), meta.bounds.max())
        }
        None => (Vec3::new(-0.3, 0.0, -0.3), Vec3::new(0.3, 1.6, 0.3)),
    };
    // Generous pick box: characters are thin and move.
    let pick_min = Vec3::new(min.x.min(-0.35) - 0.1, 0.0, min.z.min(-0.35) - 0.1);
    let pick_max = Vec3::new(
        max.x.max(0.35) + 0.1,
        max.y.max(1.0) + 0.1,
        max.z.max(0.35) + 0.1,
    );
    commands.entity(add.entity).insert((
        Transform::from_translation(pos).with_rotation(Quat::from_rotation_y(heading)),
        Visibility::default(),
        LevelMember(peon_level(pos.y)),
        Pickable3d::new(pick_min, pick_max, PickKind::Peon),
        Gait::default(),
        PeonVisual {
            from: pos,
            to: pos,
            initialized: motion.is_some(),
            yaw: heading,
            head_height: max.y.max(1.0),
            ..default()
        },
    ));
    if let Some(species) = species {
        let outfit = match peon.role {
            PeonRole::Staff { role } => Some(CharacterOutfit::Staff {
                role,
                model: species.model.clone(),
            }),
            PeonRole::Crew { .. } | PeonRole::Passenger { .. } => {
                CharacterOutfit::visitor(&species.model, &peon.name)
            }
        };
        if let Some(outfit) = outfit {
            commands.entity(add.entity).insert(outfit);
        }
    }
    if matches!(peon.role, PeonRole::Passenger { .. }) {
        commands.entity(add.entity).with_child((
            Mesh3d(ring.mesh.clone()),
            MeshMaterial3d(ring.material.clone()),
            Transform::from_xyz(0.0, 0.03, 0.0)
                .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
            bevy::light::NotShadowCaster,
        ));
    }
    let size = Vec3::new(0.6, max.y.max(1.0), 0.5);
    match species {
        Some(species) => models.attach_character(
            &mut commands,
            add.entity,
            &species.model_path(),
            &species.id,
            size,
            entity_phase(add.entity),
        ),
        None => {
            warn!("no species `{}`", peon.species);
            let _ = placeholder_color(&peon.species);
            models.attach(
                &mut commands,
                add.entity,
                "models/characters/missing.glb",
                &peon.species,
                size,
            );
        }
    }
}

/// Where an occupied socket puts a peon: its feet (or seat) and facing.
pub fn occupied_pose(
    occupying: &Occupying,
    objects: &Query<&PlacedObject>,
    metas: &ModelMetas,
) -> Option<(Vec3, f32)> {
    let object = objects.get(occupying.object).ok()?;
    let pose = metas.object_socket(object, &occupying.socket)?;
    let floor = protocol::coords::level_floor_y(object.origin.level);
    let y = if occupying.sitting {
        // Seated on the socket; a seat with no height gets a chair's.
        if pose.pos.y - floor < 0.2 {
            floor + 0.45
        } else {
            pose.pos.y
        }
    } else {
        floor
    };
    Some((Vec3::new(pose.pos.x, y, pose.pos.z), pose.yaw))
}

/// What a peon's hands and legs do standing still, from its activity and
/// whether it is seated.
pub fn peon_action(activity: Option<Activity>, seated: bool, staff_at_post: bool) -> Action {
    match (activity, seated) {
        (Some(Activity::Eating), true) => Action::Eat,
        (_, true) => Action::Sit,
        (Some(Activity::Serving | Activity::Working | Activity::Washing | Activity::Playing), _) => {
            Action::Work
        }
        _ if staff_at_post => Action::Work,
        _ => Action::Idle,
    }
}

/// Glides each peon towards its latest replicated position at its walking
/// speed, turns it to face its way, and sets its gait. A peon occupying a
/// socket glides onto it instead.
pub(crate) fn move_peons(
    time: Res<Time<crate::clock::AnimationTime>>,
    clock: Option<Res<GameClock>>,
    metas: Res<ModelMetas>,
    objects: Query<&PlacedObject>,
    mut peons: Query<(
        Ref<PeonMotion>,
        Option<Ref<Occupying>>,
        Option<&PeonStatus>,
        Has<protocol::peons::StaffMember>,
        &mut PeonVisual,
        &mut Transform,
        &mut Gait,
        &mut LevelMember,
    )>,
) {
    let dt = time.delta_secs().min(0.1);
    let multiplier = clock.map_or(1.0, |clock| clock.speed.multiplier() as f32);
    for (motion, occupying, status, is_staff, mut visual, mut transform, mut gait, mut level) in
        &mut peons
    {
        let seat = occupying
            .as_ref()
            .and_then(|o| occupied_pose(o, &objects, &metas).map(|pose| (pose, o.sitting)));
        if let Some(((at, yaw), sitting)) = seat {
            // Glide onto the socket, then hold it.
            if occupying.as_ref().is_some_and(|o| o.is_changed()) || visual.to != at {
                visual.from = transform.translation;
                visual.to = at;
                visual.elapsed = 0.0;
                visual.duration = (transform.translation.distance(at) / 2.0).min(0.4);
            }
            if visual.duration > 0.0 {
                visual.elapsed = (visual.elapsed + dt).min(visual.duration);
                let t = visual.elapsed / visual.duration;
                transform.translation = visual.from.lerp(visual.to, t);
            } else {
                transform.translation = at;
            }
            let mut delta = (yaw - visual.yaw).rem_euclid(TAU);
            if delta > PI {
                delta -= TAU;
            }
            visual.yaw += delta.clamp(-TURN_RATE * dt, TURN_RATE * dt);
            transform.rotation = Quat::from_rotation_y(visual.yaw);
            let next = Gait {
                walking: false,
                speed: 0.0,
                action: peon_action(status.map(|s| s.activity), sitting, is_staff),
            };
            if *gait != next {
                *gait = next;
            }
            let member = LevelMember(peon_level(transform.translation.y - 0.5));
            if *level != member {
                *level = member;
            }
            continue;
        }
        // A new position, or just up from a seat.
        if motion.is_changed() || visual.to != motion.pos {
            let current = transform.translation;
            if !visual.initialized || current.distance(motion.pos) > SNAP_DISTANCE {
                visual.initialized = true;
                visual.from = motion.pos;
                visual.to = motion.pos;
                visual.elapsed = 0.0;
                visual.duration = 0.0;
                transform.translation = motion.pos;
                visual.yaw = motion.heading;
            } else {
                // Walk from where it is drawn to where it is, at its own
                // pace sped up by the game speed, plus a little to catch up.
                let pace = if motion.speed > 0.05 {
                    motion.speed
                } else {
                    1.3
                } * multiplier.max(1.0)
                    * 1.1;
                visual.from = current;
                visual.to = motion.pos;
                visual.elapsed = 0.0;
                visual.duration = current.distance(motion.pos) / pace;
            }
        }
        let before = transform.translation;
        if visual.duration > 0.0 {
            visual.elapsed = (visual.elapsed + dt).min(visual.duration);
            let t = visual.elapsed / visual.duration;
            transform.translation = visual.from.lerp(visual.to, t);
        } else {
            transform.translation = visual.to;
        }
        let step = transform.translation - before;
        let ground_speed = Vec2::new(step.x, step.z).length() / dt.max(1e-4);
        // Between updates a walker may wait a moment for the next one; keep
        // the legs going while the server says it is moving.
        let walking = ground_speed > 0.15 || motion.moving;
        // Face the way it walks; when standing, the way the server says.
        let target_yaw = if ground_speed > 0.15 {
            step.x.atan2(step.z)
        } else if motion.moving {
            visual.yaw
        } else {
            motion.heading
        };
        let mut delta = (target_yaw - visual.yaw).rem_euclid(TAU);
        if delta > PI {
            delta -= TAU;
        }
        let max_turn = TURN_RATE * dt;
        visual.yaw += delta.clamp(-max_turn, max_turn);
        let rotation = Quat::from_rotation_y(visual.yaw);
        if transform.rotation != rotation {
            transform.rotation = rotation;
        }
        let next = Gait {
            walking,
            speed: if walking {
                ground_speed.max(motion.speed)
            } else {
                0.0
            },
            action: peon_action(status.map(|s| s.activity), false, false),
        };
        if *gait != next {
            *gait = next;
        }
        let member = LevelMember(peon_level(transform.translation.y));
        if *level != member {
            *level = member;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phases_spread() {
        let a = entity_phase(Entity::from_raw_u32(1).unwrap());
        let b = entity_phase(Entity::from_raw_u32(2).unwrap());
        assert!((0.0..1.0).contains(&a) && (0.0..1.0).contains(&b));
        assert_ne!(a, b);
    }

    #[test]
    fn peons_on_stairs_belong_to_the_lower_level() {
        assert_eq!(peon_level(0.0), 0);
        assert_eq!(peon_level(1.5), 0);
        assert_eq!(peon_level(2.9), 0);
        assert_eq!(peon_level(3.0), 1);
        assert_eq!(peon_level(4.4), 1);
    }

    #[test]
    fn levels_from_height() {
        assert_eq!(level_of(0.0), 0);
        assert_eq!(level_of(0.06), 0);
        assert_eq!(level_of(3.0), 1);
        assert_eq!(level_of(6.1), 2);
    }
}
