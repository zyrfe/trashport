//! A model's meshes and materials, read out of its loaded glTF scene, so the
//! same model can be drawn without spawning a scene instance: merged into one
//! mesh per material (wall posts), or with swapped materials (the ghost).

use std::collections::HashMap;
use std::sync::Arc;

use bevy::gltf::GltfAssetLabel;
use bevy::mesh::skinning::SkinnedMesh;
use bevy::prelude::*;
use bevy::world_serialization::WorldAsset;

/// One mesh of a model, with its material and its transform from the model root.
#[derive(Clone, Debug)]
pub struct ModelPart {
    pub mesh: Handle<Mesh>,
    pub material: Handle<StandardMaterial>,
    pub transform: Transform,
}

/// The parts of models by path, loaded on request.
#[derive(Resource, Default)]
pub struct ModelParts {
    entries: HashMap<String, PartsEntry>,
    /// Bumped whenever a model's parts become ready, so users can redraw.
    pub generation: u32,
}

enum PartsEntry {
    Loading(Handle<WorldAsset>),
    Ready(Arc<[ModelPart]>),
}

impl ModelParts {
    /// The parts of the model at `model_path`, or `None` while it loads.
    /// The first call starts loading it.
    pub fn get_or_load(
        &mut self,
        asset_server: &AssetServer,
        model_path: &str,
    ) -> Option<Arc<[ModelPart]>> {
        match self.entries.get(model_path) {
            Some(PartsEntry::Ready(parts)) => Some(parts.clone()),
            Some(PartsEntry::Loading(_)) => None,
            None => {
                let handle =
                    asset_server.load(GltfAssetLabel::Scene(0).from_asset(model_path.to_owned()));
                self.entries
                    .insert(model_path.to_owned(), PartsEntry::Loading(handle));
                None
            }
        }
    }

    /// The parts of a model that has finished loading.
    pub fn get(&self, model_path: &str) -> Option<Arc<[ModelPart]>> {
        match self.entries.get(model_path) {
            Some(PartsEntry::Ready(parts)) => Some(parts.clone()),
            _ => None,
        }
    }
}

/// Reads parts out of scenes that have finished loading.
pub(crate) fn extract_parts(worlds: Res<Assets<WorldAsset>>, mut parts: ResMut<ModelParts>) {
    let mut ready = Vec::new();
    for (path, entry) in &parts.entries {
        if let PartsEntry::Loading(handle) = entry
            && let Some(asset) = worlds.get(handle)
        {
            ready.push((path.clone(), read_parts(&asset.world)));
        }
    }
    if ready.is_empty() {
        return;
    }
    for (path, list) in ready {
        if list.is_empty() {
            warn!("model `{path}` has no static meshes");
        }
        parts.entries.insert(path, PartsEntry::Ready(list.into()));
    }
    parts.generation = parts.generation.wrapping_add(1);
}

/// Every static mesh in a scene world, with its transform from the scene root.
fn read_parts(world: &World) -> Vec<ModelPart> {
    let mut list = Vec::new();
    for entity in world.iter_entities() {
        let (Some(mesh), Some(material)) = (
            entity.get::<Mesh3d>(),
            entity.get::<MeshMaterial3d<StandardMaterial>>(),
        ) else {
            continue;
        };
        if entity.contains::<SkinnedMesh>() {
            continue;
        }
        // Compose local transforms up to the root.
        let mut transform = entity.get::<Transform>().copied().unwrap_or_default();
        let mut parent = entity.get::<ChildOf>().map(ChildOf::parent);
        while let Some(id) = parent {
            let Ok(up) = world.get_entity(id) else { break };
            let local = up.get::<Transform>().copied().unwrap_or_default();
            transform = local * transform;
            parent = up.get::<ChildOf>().map(ChildOf::parent);
        }
        list.push(ModelPart {
            mesh: mesh.0.clone(),
            material: material.0.clone(),
            transform,
        });
    }
    list
}

/// Merges copies of `parts` placed at each of `placements` into one mesh per
/// material. Parts whose mesh data is not on the CPU are skipped.
pub fn merge_instances(
    parts: &[ModelPart],
    placements: &[Transform],
    meshes: &Assets<Mesh>,
) -> Vec<(Mesh, Handle<StandardMaterial>)> {
    let mut merged: Vec<(Mesh, Handle<StandardMaterial>)> = Vec::new();
    for part in parts {
        let Some(source) = meshes.get(&part.mesh) else {
            continue;
        };
        let mut combined: Option<Mesh> = None;
        for placement in placements {
            let Ok(copy) = source
                .clone()
                .try_transformed_by(placement.mul_transform(part.transform))
            else {
                break;
            };
            match &mut combined {
                None => combined = Some(copy),
                Some(mesh) => {
                    if mesh.merge(&copy).is_err() {
                        break;
                    }
                }
            }
        }
        if let Some(mesh) = combined {
            // Merge into an existing entry with the same material, if compatible.
            let joined = merged
                .iter_mut()
                .find(|(_, material)| *material == part.material)
                .is_some_and(|(existing, _)| existing.merge(&mesh).is_ok());
            if !joined {
                merged.push((mesh, part.material.clone()));
            }
        }
    }
    merged
}
