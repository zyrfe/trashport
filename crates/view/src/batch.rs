//! Many copies of a model drawn as a few merged meshes, one per material,
//! without an entity per copy. Wall panels and posts are merged per chunk,
//! and so is litter.
//!
//! A [`ModelTemplate`] is a model's parts read once into plain vertex
//! arrays; a [`Batcher`] appends transformed copies of templates and builds
//! the merged meshes. Appending is a tight loop over arrays, so rebuilding a
//! chunk with a few thousand pieces takes a few milliseconds.

use std::collections::HashMap;
use std::sync::Arc;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, VertexAttributeValues};
use bevy::prelude::*;
use bevy::render::render_resource::PrimitiveTopology;

use crate::parts::{ModelPart, ModelParts};

/// One part of a model as vertex arrays in the model's root space.
#[derive(Clone, Debug)]
pub struct PartTemplate {
    pub material: Handle<StandardMaterial>,
    positions: Vec<Vec3>,
    normals: Vec<Vec3>,
    uvs: Option<Vec<[f32; 2]>>,
    colors: Option<Vec<[f32; 4]>>,
    indices: Vec<u32>,
}

/// Every static part of a model, ready to be copied into a [`Batcher`].
#[derive(Clone, Debug, Default)]
pub struct ModelTemplate {
    pub parts: Vec<PartTemplate>,
    /// Bounds of all parts in model space.
    pub min: Vec3,
    pub max: Vec3,
}

impl ModelTemplate {
    /// Reads `parts` out of their meshes. Parts whose mesh is not on the CPU
    /// or is not a triangle list are skipped.
    pub fn from_parts(parts: &[ModelPart], meshes: &Assets<Mesh>) -> Self {
        let mut template = ModelTemplate {
            parts: Vec::new(),
            min: Vec3::splat(f32::MAX),
            max: Vec3::splat(f32::MIN),
        };
        for part in parts {
            let Some(mesh) = meshes.get(&part.mesh) else {
                continue;
            };
            if mesh.primitive_topology() != PrimitiveTopology::TriangleList {
                continue;
            }
            let Some(VertexAttributeValues::Float32x3(positions)) =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                continue;
            };
            let affine = part.transform.compute_affine();
            let positions: Vec<Vec3> = positions
                .iter()
                .map(|p| affine.transform_point3(Vec3::from_array(*p)))
                .collect();
            let normals: Vec<Vec3> = match mesh.attribute(Mesh::ATTRIBUTE_NORMAL) {
                Some(VertexAttributeValues::Float32x3(normals)) => normals
                    .iter()
                    .map(|n| {
                        affine
                            .transform_vector3(Vec3::from_array(*n))
                            .normalize_or(Vec3::Y)
                    })
                    .collect(),
                _ => vec![Vec3::Y; positions.len()],
            };
            let uvs = match mesh.attribute(Mesh::ATTRIBUTE_UV_0) {
                Some(VertexAttributeValues::Float32x2(uvs)) => Some(uvs.clone()),
                _ => None,
            };
            let colors = match mesh.attribute(Mesh::ATTRIBUTE_COLOR) {
                Some(VertexAttributeValues::Float32x4(colors)) => Some(colors.clone()),
                _ => None,
            };
            let indices: Vec<u32> = match mesh.indices() {
                Some(Indices::U16(list)) => list.iter().map(|&i| i as u32).collect(),
                Some(Indices::U32(list)) => list.clone(),
                None => (0..positions.len() as u32).collect(),
            };
            for p in &positions {
                template.min = template.min.min(*p);
                template.max = template.max.max(*p);
            }
            template.parts.push(PartTemplate {
                material: part.material.clone(),
                positions,
                normals,
                uvs,
                colors,
                indices,
            });
        }
        if template.parts.is_empty() {
            template.min = Vec3::ZERO;
            template.max = Vec3::ZERO;
        }
        template
    }

    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    /// Triangles in one copy.
    pub fn triangles(&self) -> usize {
        self.parts.iter().map(|p| p.indices.len() / 3).sum()
    }
}

/// Templates by model path, built from [`ModelParts`] once a model is ready.
#[derive(Resource, Default)]
pub struct ModelTemplates {
    entries: HashMap<String, Arc<ModelTemplate>>,
}

impl ModelTemplates {
    /// The template of the model at `model_path`, or `None` while it loads.
    /// The first call starts loading it.
    pub fn get_or_load(
        &mut self,
        parts: &mut ModelParts,
        asset_server: &AssetServer,
        meshes: &Assets<Mesh>,
        model_path: &str,
    ) -> Option<Arc<ModelTemplate>> {
        if let Some(template) = self.entries.get(model_path) {
            return Some(template.clone());
        }
        let model = parts.get_or_load(asset_server, model_path)?;
        let template = Arc::new(ModelTemplate::from_parts(&model, meshes));
        if template.is_empty() {
            warn!("model `{model_path}` has no parts that can be batched");
        }
        self.entries
            .insert(model_path.to_owned(), template.clone());
        Some(template)
    }
}

#[derive(Default)]
struct Group {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    colors: Vec<[f32; 4]>,
    any_uvs: bool,
    any_colors: bool,
    indices: Vec<u32>,
}

/// Collects transformed copies of templates, grouped by material.
#[derive(Default)]
pub struct Batcher {
    groups: Vec<(Handle<StandardMaterial>, Group)>,
    lookup: HashMap<AssetId<StandardMaterial>, usize>,
}

impl Batcher {
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    /// Appends one copy of `template` placed by `transform`.
    pub fn add(&mut self, template: &ModelTemplate, transform: &Transform) {
        let affine = transform.compute_affine();
        // Normals use the inverse transpose; for uniform scale and rotation
        // the plain rotation is enough, and non-uniform scale is only ever
        // vertical squashing, where renormalising is close enough.
        let matrix = affine.matrix3;
        for part in &template.parts {
            let index = *self
                .lookup
                .entry(part.material.id())
                .or_insert_with(|| {
                    self.groups
                        .push((part.material.clone(), Group::default()));
                    self.groups.len() - 1
                });
            let group = &mut self.groups[index].1;
            let base = group.positions.len() as u32;
            let before = group.positions.len();
            group.positions.extend(
                part.positions
                    .iter()
                    .map(|p| affine.transform_point3(*p).to_array()),
            );
            group.normals.extend(part.normals.iter().map(|n| {
                (matrix * Vec3A::from(*n))
                    .normalize_or(Vec3A::Y)
                    .to_array()
            }));
            match &part.uvs {
                Some(uvs) => {
                    if !group.any_uvs {
                        group.uvs.resize(before, [0.0, 0.0]);
                        group.any_uvs = true;
                    }
                    group.uvs.extend_from_slice(uvs);
                }
                None if group.any_uvs => {
                    group
                        .uvs
                        .resize(group.positions.len(), [0.0, 0.0]);
                }
                None => {}
            }
            match &part.colors {
                Some(colors) => {
                    if !group.any_colors {
                        group.colors.resize(before, [1.0; 4]);
                        group.any_colors = true;
                    }
                    group.colors.extend_from_slice(colors);
                }
                None if group.any_colors => {
                    group.colors.resize(group.positions.len(), [1.0; 4]);
                }
                None => {}
            }
            group
                .indices
                .extend(part.indices.iter().map(|i| i + base));
        }
    }

    /// The merged meshes, one per material.
    pub fn finish(self) -> Vec<(Mesh, Handle<StandardMaterial>)> {
        self.groups
            .into_iter()
            .filter(|(_, group)| !group.indices.is_empty())
            .map(|(material, group)| {
                let mut mesh = Mesh::new(
                    PrimitiveTopology::TriangleList,
                    RenderAssetUsages::RENDER_WORLD,
                )
                .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, group.positions)
                .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, group.normals);
                if group.any_uvs {
                    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, group.uvs);
                }
                if group.any_colors {
                    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, group.colors);
                }
                (mesh.with_inserted_indices(Indices::U32(group.indices)), material)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube_template() -> ModelTemplate {
        let mut meshes = Assets::<Mesh>::default();
        let mesh = meshes.add(Mesh::from(Cuboid::new(1.0, 1.0, 1.0)));
        let parts = [ModelPart {
            mesh,
            material: Handle::default(),
            transform: Transform::from_xyz(0.0, 0.5, 0.0),
        }];
        ModelTemplate::from_parts(&parts, &meshes)
    }

    #[test]
    fn copies_merge_into_one_mesh_per_material() {
        let template = cube_template();
        assert!((template.min - Vec3::new(-0.5, 0.0, -0.5)).length() < 1e-5);
        let mut batch = Batcher::default();
        for i in 0..3 {
            batch.add(&template, &Transform::from_xyz(i as f32 * 2.0, 0.0, 0.0));
        }
        let merged = batch.finish();
        assert_eq!(merged.len(), 1);
        let mesh = &merged[0].0;
        assert_eq!(mesh.count_vertices(), 24 * 3);
        assert_eq!(mesh.indices().unwrap().len(), 36 * 3);
        let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("positions");
        };
        let max_x = positions.iter().map(|p| p[0]).fold(f32::MIN, f32::max);
        assert!((max_x - 4.5).abs() < 1e-5);
    }
}
