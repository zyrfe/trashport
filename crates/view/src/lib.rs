//! Drawing the replicated world: floors and walls meshed per chunk, placed
//! objects (models with placeholder fallback), and the desert around them.
//!
//! To draw a new kind of replicated entity, add an observer on
//! `On<Add<YourComponent>>` that inserts a `Transform`, `Visibility` and
//! [`camera::LevelMember`], then calls [`ModelSpawner::attach`] for the model
//! or its placeholder, as [`objects`] does for `PlacedObject`. The server
//! never runs this crate, so the observer only sees replicated entities.

pub mod environment;
pub mod mesh;
pub mod objects;

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;
use camera::LevelMember;
use grid::{ChunkChanged, Grid};
use protocol::coords::{ChunkKey, WALL_HEIGHT};
use protocol::defs::GameData;

pub use objects::{
    ModelAssets, ModelScene, ModelSpawner, ModelVisual, placeholder_color, placeholder_height,
};

pub struct ViewPlugin;

impl Plugin for ViewPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ModelAssets>()
            .init_resource::<ChunkVisuals>()
            .init_resource::<WallDisplay>()
            .add_observer(objects::add_object_visual)
            .add_systems(Startup, (environment::setup_lighting, setup_materials))
            .add_systems(
                Update,
                (
                    environment::add_haze,
                    environment::build_terrain,
                    toggle_low_walls,
                    remesh_chunks,
                ),
            );
    }
}

/// How walls are drawn.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct WallDisplay {
    /// Draw walls low so rooms can be seen into. Toggled with V.
    pub low: bool,
}

impl WallDisplay {
    pub fn height(&self) -> f32 {
        if self.low { 0.5 } else { WALL_HEIGHT }
    }
}

/// The vertex-coloured material shared by floors and walls.
#[derive(Resource)]
pub struct GridMaterial(pub Handle<StandardMaterial>);

fn setup_materials(mut commands: Commands, mut materials: ResMut<Assets<StandardMaterial>>) {
    commands.insert_resource(GridMaterial(materials.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.85,
        reflectance: 0.3,
        ..default()
    })));
}

/// The floor and wall entities of each chunk.
#[derive(Resource, Default)]
pub struct ChunkVisuals(HashMap<ChunkKey, ChunkVisual>);

struct ChunkVisual {
    floor: Option<Entity>,
    walls: Option<Entity>,
}

fn toggle_low_walls(
    keys: Res<ButtonInput<KeyCode>>,
    mut display: ResMut<WallDisplay>,
    grid: Res<Grid>,
    mut changed: MessageWriter<ChunkChanged>,
) {
    if keys.just_pressed(KeyCode::KeyV) {
        display.low = !display.low;
        for (key, _) in grid.chunks() {
            changed.write(ChunkChanged(key));
        }
    }
}

/// Rebuilds the meshes of changed chunks and their neighbours, whose corner
/// posts can depend on them.
fn remesh_chunks(
    mut commands: Commands,
    mut changed: MessageReader<ChunkChanged>,
    grid: Res<Grid>,
    data: Res<GameData>,
    display: Res<WallDisplay>,
    material: Res<GridMaterial>,
    mut visuals: ResMut<ChunkVisuals>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let mut dirty = HashSet::new();
    for ChunkChanged(key) in changed.read() {
        for (dx, dz) in [
            (0, 0),
            (1, 0),
            (-1, 0),
            (0, 1),
            (0, -1),
            (1, 1),
            (-1, -1),
            (1, -1),
            (-1, 1),
        ] {
            let neighbour = key.offset(dx, dz);
            if grid.chunk(neighbour).is_some() || visuals.0.contains_key(&neighbour) {
                dirty.insert(neighbour);
            }
        }
    }
    for key in dirty {
        let floor = mesh::floor_mesh(&grid, &data, key);
        let walls = mesh::wall_mesh(&grid, &data, key, display.height());
        let visual = visuals.0.entry(key).or_insert(ChunkVisual {
            floor: None,
            walls: None,
        });
        for (slot, built) in [(&mut visual.floor, floor), (&mut visual.walls, walls)] {
            if built.is_empty() {
                if let Some(entity) = slot.take() {
                    commands.entity(entity).despawn();
                }
                continue;
            }
            let handle = meshes.add(built.build());
            match slot {
                Some(entity) => {
                    commands.entity(*entity).insert(Mesh3d(handle));
                }
                None => {
                    *slot = Some(
                        commands
                            .spawn((
                                Mesh3d(handle),
                                MeshMaterial3d(material.0.clone()),
                                Transform::IDENTITY,
                                Visibility::default(),
                                LevelMember(key.level),
                            ))
                            .id(),
                    );
                }
            }
        }
    }
}
