//! Pest nests and their critters.
//!
//! A nest is a replicated entity with a population number; critters are not
//! entities on the server. Each client draws the nest's model once it has
//! been discovered, and a handful of animated critters wandering within a
//! couple of tiles of it, their number scaled from the population and
//! capped. An undiscovered nest is not drawn; a lone critter now and then
//! hints that something is there.
//!
//! Critters walk paths worked out from the nest's tile, their index and the
//! game time, so they move smoothly, never jitter on updates, and look the
//! same on every client. They share the character library's scene and
//! animation graph like any other character.

use bevy::prelude::*;
use camera::LevelMember;
use content::AssetsRoot;
use grid::Grid;
use protocol::coords::TilePos;
use protocol::defs::GameData;
use protocol::pests::Nest;

use crate::characters::Gait;
use crate::clock::SmoothTick;
use crate::mesh::FLOOR_TOP;
use crate::picking::{PickKind, Pickable3d};
use crate::sidecars::Sidecars;
use crate::ModelSpawner;

/// The most critters drawn around one nest.
pub const MAX_CRITTERS: usize = 8;
/// Critters drawn per this many of population.
pub const POPULATION_PER_CRITTER: u16 = 4;
/// How far from the nest critters roam, in metres.
pub const ROAM_RADIUS: f32 = 2.2;
/// Seconds of game time per leg of a critter's wander.
const LEG_SECONDS: f32 = 3.2;
/// Part of each leg spent moving; the rest it sniffs about.
const MOVING_PART: f32 = 0.5;

/// How many critters to draw for a nest.
pub fn critter_count(nest: &Nest) -> usize {
    if nest.population == 0 {
        0
    } else if !nest.discovered {
        1
    } else {
        (nest.population.div_ceil(POPULATION_PER_CRITTER) as usize).clamp(1, MAX_CRITTERS)
    }
}

/// Client-side state of a drawn nest.
#[derive(Component, Debug, Default)]
pub struct NestVisual {
    critters: Vec<Entity>,
    model: Option<Entity>,
    pest: String,
}

/// One critter, at its nest.
#[derive(Component, Debug, Clone, Copy)]
pub struct Critter {
    nest: Entity,
    tile: TilePos,
    index: u32,
    /// The nest is undiscovered: this one only shows now and then.
    stray: bool,
}

fn hash(tile: TilePos, index: u32, leg: i64) -> u32 {
    let mut h = (tile.x as u32).wrapping_mul(0x8da6_b343)
        ^ (tile.z as u32).wrapping_mul(0xd816_3841)
        ^ index.wrapping_mul(0x2c1b_3c6d)
        ^ (leg as u32).wrapping_mul(0x9e37_79b9);
    h ^= h >> 15;
    h = h.wrapping_mul(0x297a_2d39);
    h ^ (h >> 13)
}

/// A point of a critter's wander, relative to the nest's centre.
pub fn waypoint(tile: TilePos, index: u32, leg: i64) -> Vec2 {
    let h = hash(tile, index, leg);
    let angle = (h & 0xffff) as f32 / 65535.0 * std::f32::consts::TAU;
    let r = ROAM_RADIUS * (0.35 + 0.65 * ((h >> 16) & 0xff) as f32 / 255.0);
    Vec2::from_angle(angle) * r
}

/// Where a critter is at `seconds` of game time, which way it faces, and
/// whether it is moving.
pub fn critter_pose(tile: TilePos, index: u32, seconds: f32) -> (Vec2, f32, bool) {
    let offset = index as f32 * 0.77;
    let t = seconds / LEG_SECONDS + offset;
    let leg = t.floor() as i64;
    let within = t - leg as f32;
    let from = waypoint(tile, index, leg);
    let to = waypoint(tile, index, leg + 1);
    let dir = to - from;
    let heading = dir.x.atan2(dir.y);
    if within < MOVING_PART {
        let u = within / MOVING_PART;
        let eased = u * u * (3.0 - 2.0 * u);
        (from.lerp(to, eased), heading, true)
    } else {
        (to, heading, false)
    }
}

pub(crate) fn add_nest_visual(
    add: On<Add<Nest>>,
    mut commands: Commands,
    nests: Query<&Nest>,
    grid: Res<Grid>,
) {
    let Ok(nest) = nests.get(add.entity) else {
        return;
    };
    let ground = if grid.has_floor(nest.tile) { FLOOR_TOP } else { 0.0 };
    let at = nest.tile.center() + Vec3::Y * ground;
    commands.entity(add.entity).insert((
        Transform::from_translation(at),
        Visibility::default(),
        LevelMember(nest.tile.level),
        Pickable3d {
            enabled: nest.discovered,
            ..Pickable3d::new(
                Vec3::new(-0.5, 0.0, -0.5),
                Vec3::new(0.5, 0.6, 0.5),
                PickKind::Object,
            )
        },
        NestVisual {
            pest: nest.pest.clone(),
            ..default()
        },
    ));
}

/// Shows the nest once found, and keeps the number of critters in step with
/// its population.
pub(crate) fn update_nests(
    mut commands: Commands,
    data: Res<GameData>,
    root: Res<AssetsRoot>,
    mut sidecars: ResMut<Sidecars>,
    mut nests: Query<(Entity, Ref<Nest>, &mut NestVisual, &mut Pickable3d)>,
    mut models: ModelSpawner,
) {
    for (entity, nest, mut visual, mut pickable) in &mut nests {
        if !nest.is_changed() && !visual.critters.is_empty() {
            continue;
        }
        let def = data.pest(&visual.pest);
        if nest.discovered && visual.model.is_none() {
            let model = commands
                .spawn((Transform::IDENTITY, Visibility::default(), ChildOf(entity)))
                .id();
            let path = def.map_or("models/props/pest_nest.glb".to_owned(), |d| d.nest_model_path());
            models.attach(
                &mut commands,
                model,
                &path,
                "pest_nest",
                Vec3::new(0.7, 0.35, 0.7),
            );
            visual.model = Some(model);
        }
        if pickable.enabled != nest.discovered {
            pickable.enabled = nest.discovered;
        }
        let wanted = critter_count(&nest);
        let stray = !nest.discovered;
        // A change of discovery redraws the critters.
        let mismatched = visual.critters.len() != wanted;
        if !mismatched && !nest.is_changed() {
            continue;
        }
        while visual.critters.len() > wanted {
            if let Some(critter) = visual.critters.pop() {
                commands.entity(critter).despawn();
            }
        }
        let (critter_path, size) = match def {
            Some(def) => {
                let meta = sidecars.get(&root, &def.meta_path());
                (def.model_path(), meta.bounds.size().max(Vec3::splat(0.15)))
            }
            None => (
                "models/characters/scuttler.glb".to_owned(),
                Vec3::new(0.3, 0.2, 0.4),
            ),
        };
        while visual.critters.len() < wanted {
            let index = visual.critters.len() as u32;
            let critter = commands
                .spawn((
                    Transform::IDENTITY,
                    Visibility::Hidden,
                    Gait::default(),
                    Critter {
                        nest: entity,
                        tile: nest.tile,
                        index,
                        stray,
                    },
                    ChildOf(entity),
                ))
                .id();
            models.attach_character(
                &mut commands,
                critter,
                &critter_path,
                &visual.pest,
                Vec3::new(size.x.min(0.5), size.y.min(0.35), size.z.min(0.6)),
                crate::peons::entity_phase(critter),
            );
            visual.critters.push(critter);
        }
        for &critter in &visual.critters {
            commands.entity(critter).insert(Critter {
                nest: entity,
                tile: nest.tile,
                index: visual
                    .critters
                    .iter()
                    .position(|c| *c == critter)
                    .unwrap_or(0) as u32,
                stray,
            });
        }
    }
}

/// Walks every critter along its wander.
pub(crate) fn move_critters(
    tick: Res<SmoothTick>,
    mut critters: Query<(&Critter, &mut Transform, &mut Gait, &mut Visibility)>,
) {
    let seconds = (tick.tick / protocol::clock::TICKS_PER_SECOND) as f32;
    for (critter, mut transform, mut gait, mut visibility) in &mut critters {
        let (at, heading, moving) = critter_pose(critter.tile, critter.index, seconds);
        let next = Transform::from_xyz(at.x, 0.0, at.y).with_rotation(Quat::from_rotation_y(heading));
        transform.set_if_neq(next);
        let speed = if moving {
            (waypoint(critter.tile, critter.index, 0) - waypoint(critter.tile, critter.index, 1))
                .length()
                .max(1.0)
                / (LEG_SECONDS * MOVING_PART)
        } else {
            0.0
        };
        let wanted_gait = Gait {
            walking: moving,
            speed,
            ..default()
        };
        if *gait != wanted_gait {
            *gait = wanted_gait;
        }
        // A stray from an unseen nest only shows one leg in four.
        let leg = (seconds / LEG_SECONDS + critter.index as f32 * 0.77).floor() as i64;
        let shown = !critter.stray || (leg.rem_euclid(4) == 0 && moving);
        visibility.set_if_neq(if shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        let _ = critter.nest;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nest(population: u16, discovered: bool) -> Nest {
        Nest {
            pest: "scuttler".into(),
            tile: TilePos::new(10, 10, 0),
            population,
            discovered,
        }
    }

    #[test]
    fn critters_scale_with_population_and_cap() {
        assert_eq!(critter_count(&nest(0, true)), 0);
        assert_eq!(critter_count(&nest(3, true)), 1);
        assert_eq!(critter_count(&nest(13, true)), 4);
        assert_eq!(critter_count(&nest(400, true)), MAX_CRITTERS);
        assert_eq!(critter_count(&nest(40, false)), 1);
    }

    #[test]
    fn critters_stay_near_and_move_smoothly() {
        let tile = TilePos::new(10, 10, 0);
        let mut last = critter_pose(tile, 2, 0.0).0;
        for step in 1..400 {
            let (at, _, _) = critter_pose(tile, 2, step as f32 * 0.05);
            assert!(at.length() <= ROAM_RADIUS + 1e-3);
            assert!(at.distance(last) < 0.25, "jumped at step {step}");
            last = at;
        }
        // The same on every client.
        assert_eq!(critter_pose(tile, 1, 7.3), critter_pose(tile, 1, 7.3));
    }
}
