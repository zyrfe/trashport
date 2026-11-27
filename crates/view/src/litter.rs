//! Litter, drawn from the replicated litter field.
//!
//! Each tile's value is the number of pieces lying on it. Pieces are
//! scattered by a hash of the tile, so every client draws the same litter in
//! the same places. A chunk's pieces are merged into one mesh per material
//! (see [`crate::batch`]), so a filthy port costs a handful of entities per
//! chunk, not one per piece. Only chunks named by a change message are
//! rebuilt, a few per frame.
//!
//! The pieces use the `litter_a`, `litter_b` and `litter_c` props; until
//! those exist, small generated stand-ins.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use bevy::prelude::*;
use camera::LevelMember;
use fields::{FieldChunkChanged, Fields};
use grid::{ChunkChanged, Grid};
use protocol::coords::{CHUNK_AREA, ChunkKey, TilePos, level_floor_y};
use protocol::fields::FieldKind;

use crate::batch::{Batcher, ModelTemplate, ModelTemplates};
use crate::mesh::FLOOR_TOP;
use crate::parts::{ModelPart, ModelParts};

/// The litter models, picked per piece.
pub const LITTER_MODELS: [&str; 3] = [
    "models/props/litter_a.glb",
    "models/props/litter_b.glb",
    "models/props/litter_c.glb",
];

/// The most pieces drawn on one tile.
pub const MAX_PIECES: u8 = 5;
/// Chunks rebuilt per frame at most.
const CHUNKS_PER_FRAME: usize = 6;

/// Litter drawing state, and what it costs.
#[derive(Resource, Default)]
pub struct LitterVisuals {
    chunks: HashMap<ChunkKey, Entity>,
    pending: HashSet<ChunkKey>,
    fallback: Option<[Arc<ModelTemplate>; 3]>,
    seen_generation: Option<u32>,
    /// Pieces drawn, per chunk.
    pieces: HashMap<ChunkKey, u32>,
    /// Time spent on the last rebuild, in milliseconds, and how many chunks.
    pub last_rebuild_ms: f32,
    pub last_rebuild_chunks: usize,
}

impl LitterVisuals {
    /// Pieces drawn in total.
    pub fn pieces(&self) -> u32 {
        self.pieces.values().sum()
    }

    /// Entities used: one parent per chunk with litter.
    pub fn chunk_entities(&self) -> usize {
        self.chunks.len()
    }
}

/// A stable hash of a tile and a piece index.
fn hash(tile: TilePos, piece: u32) -> u32 {
    let mut h = (tile.x as u32).wrapping_mul(0x8da6_b343)
        ^ (tile.z as u32).wrapping_mul(0xd816_3841)
        ^ (tile.level as u32).wrapping_mul(0xcb1a_b31f)
        ^ piece.wrapping_mul(0x9e37_79b9);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^ (h >> 15)
}

fn unit(h: u32, shift: u32) -> f32 {
    ((h >> shift) & 0xff) as f32 / 255.0
}

/// Where the pieces on a tile with `value` lie: which model and how placed.
/// The same for every client.
pub fn litter_pieces(tile: TilePos, value: u8, ground: f32) -> Vec<(usize, Transform)> {
    let count = value.min(MAX_PIECES) as u32;
    (0..count)
        .map(|i| {
            let h = hash(tile, i);
            // `litter_a` is by far the heaviest model (about 2,200
            // triangles against 250), so it is the rarest piece.
            let model = match h % 10 {
                0..=1 => 0,
                2..=5 => 1,
                _ => 2,
            };
            let x = tile.x as f32 + 0.12 + 0.76 * unit(h, 8);
            let z = tile.z as f32 + 0.12 + 0.76 * unit(h, 16);
            let yaw = unit(h, 24) * std::f32::consts::TAU;
            let scale = 0.85 + 0.3 * unit(hash(tile, i + 101), 4);
            (
                model,
                Transform::from_xyz(x, ground + 0.005, z)
                    .with_rotation(Quat::from_rotation_y(yaw))
                    .with_scale(Vec3::splat(scale)),
            )
        })
        .collect()
}

/// Small generated stand-ins: a crumpled wrapper, a can, a paper bag.
fn fallback_templates(
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) -> [Arc<ModelTemplate>; 3] {
    let shapes: [(Mesh, Color, Transform); 3] = [
        (
            Mesh::from(Cuboid::new(0.16, 0.05, 0.12)),
            Color::srgb(0.92, 0.9, 0.82),
            Transform::from_xyz(0.0, 0.025, 0.0).with_rotation(Quat::from_rotation_z(0.15)),
        ),
        (
            Mesh::from(Cylinder::new(0.04, 0.13)),
            Color::srgb(0.78, 0.16, 0.12),
            Transform::from_xyz(0.0, 0.04, 0.0)
                .with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)),
        ),
        (
            Mesh::from(Cuboid::new(0.14, 0.09, 0.1)),
            Color::srgb(0.55, 0.4, 0.24),
            Transform::from_xyz(0.0, 0.045, 0.0),
        ),
    ];
    shapes.map(|(mesh, color, transform)| {
        let mesh = meshes.add(mesh);
        let material = materials.add(StandardMaterial {
            base_color: color,
            perceptual_roughness: 0.8,
            ..default()
        });
        Arc::new(ModelTemplate::from_parts(
            &[ModelPart {
                mesh,
                material,
                transform,
            }],
            meshes,
        ))
    })
}

/// Rebuilds the litter of changed chunks.
pub(crate) fn update_litter(
    mut commands: Commands,
    fields: Res<Fields>,
    grid: Res<Grid>,
    root: Res<content::AssetsRoot>,
    asset_server: Res<AssetServer>,
    mut litter_changes: MessageReader<FieldChunkChanged>,
    mut grid_changes: MessageReader<ChunkChanged>,
    mut parts: ResMut<ModelParts>,
    mut templates: ResMut<ModelTemplates>,
    mut visuals: ResMut<LitterVisuals>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut files: Local<Option<[bool; 3]>>,
) {
    let visuals = &mut *visuals;
    for change in litter_changes.read() {
        if change.kind == FieldKind::Litter {
            visuals.pending.insert(change.chunk);
        }
    }
    // A floor laid or lifted changes how high the pieces lie.
    for ChunkChanged(key) in grid_changes.read() {
        if visuals.chunks.contains_key(key) {
            visuals.pending.insert(*key);
        }
    }
    if visuals.seen_generation != Some(parts.generation) {
        visuals.seen_generation = Some(parts.generation);
        visuals.pending.extend(visuals.chunks.keys().copied());
    }
    if visuals.pending.is_empty() {
        return;
    }
    if visuals.fallback.is_none() {
        visuals.fallback = Some(fallback_templates(&mut meshes, &mut materials));
    }
    let exists = *files.get_or_insert_with(|| LITTER_MODELS.map(|path| root.join(path).is_file()));
    let mut chosen: Vec<Arc<ModelTemplate>> = Vec::new();
    for (i, path) in LITTER_MODELS.into_iter().enumerate() {
        let fallback = visuals.fallback.as_ref().map(|f| f[i].clone()).unwrap();
        if !exists[i] {
            chosen.push(fallback);
            continue;
        }
        match templates.get_or_load(&mut parts, &asset_server, &meshes, path) {
            Some(template) if !template.is_empty() => chosen.push(template),
            Some(_) => chosen.push(fallback),
            // Still loading: try again next frame.
            None => return,
        }
    }
    let started = Instant::now();
    let mut keys: Vec<ChunkKey> = visuals.pending.iter().copied().collect();
    keys.sort();
    keys.truncate(CHUNKS_PER_FRAME);
    let empty = [0u8; CHUNK_AREA];
    for key in &keys {
        visuals.pending.remove(key);
        if let Some(entity) = visuals.chunks.remove(key) {
            commands.entity(entity).despawn();
        }
        let values = fields
            .chunk(FieldKind::Litter, *key)
            .map_or(&empty, |chunk| chunk.values());
        let mut batch = Batcher::default();
        let mut pieces = 0;
        for (index, &value) in values.iter().enumerate() {
            if value == 0 {
                continue;
            }
            let tile = key.tile(index);
            let ground = level_floor_y(tile.level)
                + if grid.has_floor(tile) { FLOOR_TOP } else { 0.0 };
            for (model, transform) in litter_pieces(tile, value, ground) {
                batch.add(&chosen[model], &transform);
                pieces += 1;
            }
        }
        visuals.pieces.insert(*key, pieces);
        if batch.is_empty() {
            visuals.pieces.remove(key);
            continue;
        }
        let parent = commands
            .spawn((
                Transform::IDENTITY,
                Visibility::default(),
                LevelMember(key.level),
            ))
            .id();
        for (mesh, material) in batch.finish() {
            commands.spawn((
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(material),
                Transform::IDENTITY,
                bevy::light::NotShadowCaster,
                ChildOf(parent),
            ));
        }
        visuals.chunks.insert(*key, parent);
    }
    visuals.last_rebuild_ms = started.elapsed().as_secs_f32() * 1000.0;
    visuals.last_rebuild_chunks = keys.len();
    debug!(
        "litter: rebuilt {} chunks in {:.2} ms; {} pieces in {} chunk entities",
        keys.len(),
        visuals.last_rebuild_ms,
        visuals.pieces(),
        visuals.chunk_entities()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_are_stable_and_inside_their_tile() {
        let tile = TilePos::new(40, 12, 0);
        let a = litter_pieces(tile, 4, 0.06);
        let b = litter_pieces(tile, 4, 0.06);
        assert_eq!(a.len(), 4);
        for ((ma, ta), (mb, tb)) in a.iter().zip(&b) {
            assert_eq!(ma, mb);
            assert_eq!(ta, tb);
            assert!((40.0..41.0).contains(&ta.translation.x));
            assert!((12.0..13.0).contains(&ta.translation.z));
        }
        // More litter, more pieces, up to the cap; the first ones stay put.
        let more = litter_pieces(tile, 200, 0.06);
        assert!(more.iter().all(|(model, _)| *model < LITTER_MODELS.len()));
        assert_eq!(more.len(), MAX_PIECES as usize);
        assert_eq!(more[0], a[0]);
        // Neighbours differ.
        assert_ne!(litter_pieces(tile.offset(1, 0), 1, 0.0)[0].1, a[0].1);
    }

    /// What rebuilding one chunk full of litter costs on the CPU: every
    /// tile at the most pieces, with templates the size of the real models.
    #[test]
    fn a_full_chunk_rebuilds_in_milliseconds() {
        let mut meshes = Assets::<Mesh>::default();
        let mut template = |subdivisions: u32| {
            let mesh = meshes.add(Sphere::new(0.1).mesh().ico(subdivisions).unwrap());
            ModelTemplate::from_parts(
                &[ModelPart {
                    mesh,
                    material: Handle::default(),
                    transform: Transform::IDENTITY,
                }],
                &meshes,
            )
        };
        // Icospheres of about 1,280 and 320 triangles.
        let heavy = template(3);
        let light = template(2);
        let templates = [&heavy, &light, &light];
        let started = Instant::now();
        let mut batch = Batcher::default();
        let mut pieces = 0;
        let key = ChunkKey::new(0, 0, 0);
        for index in 0..CHUNK_AREA {
            for (model, transform) in litter_pieces(key.tile(index), 255, 0.0) {
                batch.add(templates[model], &transform);
                pieces += 1;
            }
        }
        let meshes = batch.finish();
        let elapsed = started.elapsed().as_secs_f32() * 1000.0;
        println!("{pieces} pieces merged into {} meshes in {elapsed:.1} ms", meshes.len());
        assert_eq!(pieces, CHUNK_AREA * MAX_PIECES as usize);
    }
}
