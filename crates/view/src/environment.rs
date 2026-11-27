//! The desert around the port: dusty ground, sky, sun, haze and distant mesas.

use bevy::light::CascadeShadowConfigBuilder;
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::prelude::*;
use camera::OrbitCamera;
use protocol::site::Site;

use crate::mesh::{Faces, MeshBuilder, linear};

const SKY: Color = Color::srgb(0.66, 0.76, 0.87);
const HAZE: Color = Color::srgb(0.86, 0.78, 0.68);
const SAND: (u8, u8, u8) = (196, 146, 106);
const MESA: (u8, u8, u8) = (170, 98, 70);
const ROCK: (u8, u8, u8) = (132, 86, 64);
const SCRUB: (u8, u8, u8) = (120, 124, 70);

pub(crate) fn setup_lighting(mut commands: Commands) {
    commands.insert_resource(ClearColor(SKY));
    commands.insert_resource(GlobalAmbientLight {
        color: Color::srgb(0.85, 0.88, 1.0),
        brightness: 900.0,
        ..default()
    });
    commands.spawn((
        DirectionalLight {
            color: Color::srgb(1.0, 0.93, 0.82),
            illuminance: 9_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        CascadeShadowConfigBuilder {
            first_cascade_far_bound: 40.0,
            maximum_distance: 260.0,
            ..default()
        }
        .build(),
        Transform::from_xyz(-60.0, 110.0, 45.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

/// Adds the dusty haze to the camera once it exists.
pub(crate) fn add_haze(mut commands: Commands, cameras: Query<Entity, Added<OrbitCamera>>) {
    for camera in &cameras {
        commands.entity(camera).insert(DistanceFog {
            color: HAZE,
            directional_light_color: Color::srgba(1.0, 0.92, 0.75, 0.4),
            directional_light_exponent: 24.0,
            falloff: FogFalloff::Linear {
                start: 160.0,
                end: 1300.0,
            },
        });
    }
}

#[derive(Component)]
pub(crate) struct Terrain;

/// Builds the ground and scenery around the site once its size is known.
pub(crate) fn build_terrain(
    mut commands: Commands,
    site: Option<Res<Site>>,
    surfaces: Res<crate::surface::Surfaces>,
    existing: Query<Entity, With<Terrain>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some(site) = site else { return };
    if !site.is_changed() && !surfaces.is_changed() {
        return;
    }
    // The ground reads the level 0 grime texture, like the floors.
    let Some(ground_material) = surfaces.ground.clone() else {
        return;
    };
    for entity in &existing {
        commands.entity(entity).despawn();
    }
    let material = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.95,
        reflectance: 0.2,
        ..default()
    });
    let center = Vec2::new(site.size_x as f32, site.size_z as f32) * 0.5;

    commands.spawn((
        Terrain,
        Mesh3d(meshes.add(ground_mesh(&site))),
        MeshMaterial3d(ground_material),
    ));
    commands.spawn((
        Terrain,
        Mesh3d(meshes.add(scenery_mesh(&site, center))),
        MeshMaterial3d(material),
    ));
}

/// A detailed ground patch over the site and its surroundings, sitting in a
/// plain far plane that reaches the horizon.
fn ground_mesh(site: &Site) -> Mesh {
    let mut mesh = MeshBuilder::default();
    let margin = 80.0;
    let (min_x, min_z) = (-margin, -margin);
    let (max_x, max_z) = (site.size_x as f32 + margin, site.size_z as f32 + margin);
    let cell = 2.0;
    let sand = linear(SAND);
    // Noise fades out towards the patch edge so it meets the plain far plane.
    let fade = |x: f32, z: f32| {
        let edge = (x - min_x).min(max_x - x).min(z - min_z).min(max_z - z);
        (edge / 40.0).clamp(0.0, 1.0)
    };
    let color_at = |x: f32, z: f32| {
        let broad = value_noise(x * 0.025, z * 0.025) - 0.5;
        let mid = value_noise(x * 0.08 - 13.0, z * 0.08 + 5.0) - 0.5;
        let fine = value_noise(x * 0.3 + 31.0, z * 0.3 - 7.0) - 0.5;
        let amount = fade(x, z);
        let tint = 1.0 + (broad * 0.35 + mid * 0.16 + fine * 0.08) * amount;
        // Broad patches lean redder or paler, like wind-sorted dust.
        let red = 1.0 + broad * 0.16 * amount;
        [
            sand[0] * tint * red,
            sand[1] * tint,
            sand[2] * tint / red,
            1.0,
        ]
    };
    let y = -0.01;
    let mut z = min_z;
    while z < max_z {
        let mut x = min_x;
        while x < max_x {
            let corners = [
                Vec3::new(x, y, z + cell),
                Vec3::new(x + cell, y, z + cell),
                Vec3::new(x + cell, y, z),
                Vec3::new(x, y, z),
            ];
            let colors = corners.map(|corner| color_at(corner.x, corner.z));
            mesh.quad_colored(corners, Vec3::Y, colors);
            x += cell;
        }
        z += cell;
    }
    // The far plane: four big quads around the patch.
    let far = 4000.0;
    let plain = sand;
    let ring = [
        (Vec2::new(-far, -far), Vec2::new(far, min_z)),
        (Vec2::new(-far, max_z), Vec2::new(far, far)),
        (Vec2::new(-far, min_z), Vec2::new(min_x, max_z)),
        (Vec2::new(max_x, min_z), Vec2::new(far, max_z)),
    ];
    for (a, b) in ring {
        mesh.quad(
            [
                Vec3::new(a.x, y - 0.02, b.y),
                Vec3::new(b.x, y - 0.02, b.y),
                Vec3::new(b.x, y - 0.02, a.y),
                Vec3::new(a.x, y - 0.02, a.y),
            ],
            Vec3::Y,
            plain,
        );
    }
    mesh.build()
}

/// Mesas on the horizon, and rocks and scrub just outside the site.
fn scenery_mesh(site: &Site, center: Vec2) -> Mesh {
    let mut mesh = MeshBuilder::default();
    let mut rng = Rng(0x7a5c_e9d1);
    let radius = center.length() + 650.0;
    for i in 0..18 {
        let angle = i as f32 / 18.0 * std::f32::consts::TAU + rng.range(-0.15, 0.15);
        let distance = radius + rng.range(0.0, 600.0);
        let at = center + Vec2::from_angle(angle) * distance;
        let half = Vec2::new(rng.range(40.0, 160.0), rng.range(40.0, 120.0));
        let height = rng.range(30.0, 95.0);
        let color = linear(MESA);
        // A stepped mesa: a wide base and a narrower cap.
        mesh.cuboid(
            Vec3::new(at.x - half.x, -1.0, at.y - half.y),
            Vec3::new(at.x + half.x, height * 0.55, at.y + half.y),
            color,
            Faces::NO_BOTTOM,
        );
        let cap = half * rng.range(0.45, 0.8);
        mesh.cuboid(
            Vec3::new(at.x - cap.x, height * 0.55, at.y - cap.y),
            Vec3::new(at.x + cap.x, height, at.y + cap.y),
            [color[0] * 1.08, color[1] * 1.05, color[2] * 1.0, 1.0],
            Faces::NO_BOTTOM,
        );
    }
    let (size_x, size_z) = (site.size_x as f32, site.size_z as f32);
    for _ in 0..160 {
        // Outside the buildable area, within the detailed ground patch.
        let (x, z) = loop {
            let x = rng.range(-70.0, size_x + 70.0);
            let z = rng.range(-70.0, size_z + 70.0);
            if !(-2.0..size_x + 2.0).contains(&x) || !(-2.0..size_z + 2.0).contains(&z) {
                break (x, z);
            }
        };
        let scrub = rng.range(0.0, 1.0) < 0.45;
        if scrub {
            // A low tuft.
            let r = rng.range(0.3, 0.7);
            mesh.cuboid(
                Vec3::new(x - r, -0.05, z - r),
                Vec3::new(x + r, rng.range(0.25, 0.55), z + r),
                linear(SCRUB),
                Faces::NO_BOTTOM,
            );
            continue;
        }
        // A boulder: a chunky base with a smaller, offset block on top.
        let base = Vec3::new(
            rng.range(0.4, 1.3),
            rng.range(0.5, 1.2),
            rng.range(0.4, 1.2),
        );
        let color = linear(ROCK);
        mesh.cuboid(
            Vec3::new(x - base.x, -0.1, z - base.z),
            Vec3::new(x + base.x, base.y, z + base.z),
            color,
            Faces::NO_BOTTOM,
        );
        let top = base
            * Vec3::new(
                rng.range(0.4, 0.7),
                rng.range(0.4, 0.8),
                rng.range(0.4, 0.7),
            );
        let (ox, oz) = (rng.range(-0.3, 0.3) * base.x, rng.range(-0.3, 0.3) * base.z);
        mesh.cuboid(
            Vec3::new(x + ox - top.x, base.y, z + oz - top.z),
            Vec3::new(x + ox + top.x, base.y + top.y, z + oz + top.z),
            [color[0] * 1.1, color[1] * 1.08, color[2] * 1.05, 1.0],
            Faces::NO_BOTTOM,
        );
    }
    mesh.build()
}

/// Smooth value noise in [0, 1].
fn value_noise(x: f32, z: f32) -> f32 {
    let (x0, z0) = (x.floor(), z.floor());
    let (fx, fz) = (x - x0, z - z0);
    let smooth = |t: f32| t * t * (3.0 - 2.0 * t);
    let corner = |dx: f32, dz: f32| hash2((x0 + dx) as i32, (z0 + dz) as i32);
    let top = corner(0.0, 0.0) + (corner(1.0, 0.0) - corner(0.0, 0.0)) * smooth(fx);
    let bottom = corner(0.0, 1.0) + (corner(1.0, 1.0) - corner(0.0, 1.0)) * smooth(fx);
    top + (bottom - top) * smooth(fz)
}

fn hash2(x: i32, z: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343) ^ (z as u32).wrapping_mul(0xd816_3841);
    h = (h ^ (h >> 13)).wrapping_mul(0xcb1a_b31f);
    (h ^ (h >> 16)) as f32 / u32::MAX as f32
}

/// A tiny deterministic generator, so the scenery is the same every run.
struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32
    }

    fn range(&mut self, min: f32, max: f32) -> f32 {
        min + (max - min) * self.next()
    }
}
