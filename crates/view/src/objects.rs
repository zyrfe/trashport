//! Drawing placed objects: the exported model when there is one, otherwise a
//! placeholder box the size of the footprint.

use std::collections::HashMap;

use bevy::ecs::system::SystemParam;
use bevy::gltf::GltfAssetLabel;
use bevy::prelude::*;
use camera::LevelMember;
use content::{AssetsRoot, ModelMetas};
use protocol::build::PlacedObject;
use protocol::defs::{GameData, ObjectDef, ObjectLayer};

use crate::characters::{CharacterLibrary, CharacterRig};
use crate::picking::{PickKind, Pickable3d};

/// Shared meshes and materials for model visuals, and which models exist.
#[derive(Resource)]
pub struct ModelAssets {
    pub cube: Handle<Mesh>,
    tints: HashMap<String, Handle<StandardMaterial>>,
    front_material: Handle<StandardMaterial>,
    /// Whether `assets/<model path>` exists, checked once per path.
    model_exists: HashMap<String, bool>,
}

impl FromWorld for ModelAssets {
    fn from_world(world: &mut World) -> Self {
        let cube = world
            .resource_mut::<Assets<Mesh>>()
            .add(Cuboid::new(1.0, 1.0, 1.0));
        let front_material =
            world
                .resource_mut::<Assets<StandardMaterial>>()
                .add(StandardMaterial {
                    base_color: Color::srgb(0.15, 0.14, 0.13),
                    perceptual_roughness: 0.8,
                    ..default()
                });
        Self {
            cube,
            tints: HashMap::new(),
            front_material,
            model_exists: HashMap::new(),
        }
    }
}

/// Marks the child that holds a model or its placeholder.
#[derive(Component)]
pub struct ModelVisual;

/// A model scene being shown, so tools can wait for it to finish loading.
#[derive(Component)]
pub struct ModelScene(pub Handle<bevy::world_serialization::WorldAsset>);

/// The colour of an id's placeholder, stable across runs.
pub fn placeholder_color(id: &str) -> Color {
    // FNV-1a, then a finalizer so similar ids land far apart.
    let mut hash = id.bytes().fold(0x811c_9dc5u32, |h, b| {
        (h ^ b as u32).wrapping_mul(0x0100_0193)
    });
    hash ^= hash >> 16;
    hash = hash.wrapping_mul(0x7feb_352d);
    hash ^= hash >> 15;
    hash = hash.wrapping_mul(0x846c_a68b);
    hash ^= hash >> 16;
    let hue = (hash % 360) as f32;
    let saturation = 0.45 + ((hash >> 12) % 30) as f32 / 100.0;
    let lightness = 0.45 + ((hash >> 20) % 20) as f32 / 100.0;
    Color::hsl(hue, saturation, lightness)
}

/// Height of an object's placeholder box: the sidecar's bounds if there is
/// one, otherwise thin for ground objects and waist-high for the rest.
pub fn placeholder_height(def: &ObjectDef, metas: &ModelMetas) -> f32 {
    match metas.get(&def.id) {
        Some(meta) => meta.bounds.size().y.max(0.05),
        None => match def.layer {
            ObjectLayer::Ground => 0.08,
            ObjectLayer::Standard => 1.1,
        },
    }
}

/// Attaches models to entities, falling back to a placeholder box when the
/// exported file is missing. Use it to draw any new kind of replicated
/// entity: characters, ships, anything with a model.
#[derive(SystemParam)]
pub struct ModelSpawner<'w> {
    assets: ResMut<'w, ModelAssets>,
    root: Res<'w, AssetsRoot>,
    asset_server: Res<'w, AssetServer>,
    materials: ResMut<'w, Assets<StandardMaterial>>,
    characters: ResMut<'w, CharacterLibrary>,
}

impl ModelSpawner<'_> {
    /// Whether `assets/<model_path>` exists. Checked once per path.
    pub fn model_exists(&mut self, model_path: &str) -> bool {
        let root = &self.root;
        *self
            .assets
            .model_exists
            .entry(model_path.to_owned())
            .or_insert_with(|| root.join(model_path).is_file())
    }

    /// Adds a child to `entity` with the glTF scene at `model_path` (relative
    /// to the assets folder), or, if the file is missing, a box of
    /// `placeholder_size` standing on the entity's origin, tinted from
    /// `tint_id`, with a dark band on its front (+Z).
    pub fn attach(
        &mut self,
        commands: &mut Commands,
        entity: Entity,
        model_path: &str,
        tint_id: &str,
        placeholder_size: Vec3,
    ) {
        if self.model_exists(model_path) {
            let handle = self
                .asset_server
                .load(GltfAssetLabel::Scene(0).from_asset(model_path.to_owned()));
            commands.entity(entity).with_child((
                ModelVisual,
                ModelScene(handle.clone()),
                WorldAssetRoot(handle),
            ));
            return;
        }
        self.attach_placeholder(commands, entity, tint_id, placeholder_size);
    }

    /// Adds an animated character model as a child of `entity`, sharing the
    /// scene and animation graph with every other character using the same
    /// model. Falls back to a placeholder box like [`Self::attach`]. Put a
    /// [`Gait`](crate::characters::Gait) on `entity` to choose idle or walk;
    /// `phase` (0..1) offsets where in the loop this one starts.
    pub fn attach_character(
        &mut self,
        commands: &mut Commands,
        entity: Entity,
        model_path: &str,
        tint_id: &str,
        placeholder_size: Vec3,
        phase: f32,
    ) {
        if !self.model_exists(model_path) {
            self.attach_placeholder(commands, entity, tint_id, placeholder_size);
            return;
        }
        let scene = self.characters.scene(&self.asset_server, model_path);
        commands.entity(entity).with_child((
            ModelVisual,
            CharacterRig::new(model_path, phase),
            ModelScene(scene.clone()),
            WorldAssetRoot(scene),
        ));
    }

    fn attach_placeholder(
        &mut self,
        commands: &mut Commands,
        entity: Entity,
        tint_id: &str,
        placeholder_size: Vec3,
    ) {
        let materials = &mut self.materials;
        let tint = self
            .assets
            .tints
            .entry(tint_id.to_owned())
            .or_insert_with(|| {
                materials.add(StandardMaterial {
                    base_color: placeholder_color(tint_id),
                    perceptual_roughness: 0.7,
                    ..default()
                })
            })
            .clone();
        let cube = self.assets.cube.clone();
        let front = self.assets.front_material.clone();
        let size = placeholder_size;
        commands.entity(entity).with_children(|parent| {
            parent.spawn((
                ModelVisual,
                Mesh3d(cube.clone()),
                MeshMaterial3d(tint),
                Transform::from_xyz(0.0, size.y * 0.5, 0.0).with_scale(size),
            ));
            parent.spawn((
                Mesh3d(cube),
                MeshMaterial3d(front),
                Transform::from_xyz(0.0, size.y * 0.55, size.z * 0.5 + 0.01).with_scale(Vec3::new(
                    size.x * 0.7,
                    (size.y * 0.3).max(0.02),
                    0.04,
                )),
            ));
        });
    }
}

/// Replicated moves replace the position on the same entity, keeping its model.
pub(crate) fn position_object(
    event: On<Insert<PlacedObject>>,
    objects: Query<&PlacedObject>,
    mut commands: Commands,
) {
    if let Ok(object) = objects.get(event.entity) {
        commands.entity(event.entity).insert((
            Transform::from_translation(object.center())
                .with_rotation(Quat::from_rotation_y(object.rotation.yaw())),
            LevelMember(object.origin.level),
        ));
    }
}

/// Attaches the visual once when a placed object appears.
pub(crate) fn add_object_visual(
    add: On<Add<PlacedObject>>,
    mut commands: Commands,
    objects: Query<&PlacedObject>,
    data: Res<GameData>,
    metas: Res<ModelMetas>,
    mut models: ModelSpawner,
) {
    let Ok(object) = objects.get(add.entity) else {
        return;
    };
    commands.entity(add.entity).insert(Visibility::default());
    let Some(def) = data.object(&object.def) else {
        warn!("no definition for object `{}`", object.def);
        return;
    };
    // The placeholder is the unrotated footprint; it turns with its parent.
    let footprint = def.footprint();
    let size = Vec3::new(
        footprint.w as f32 - 0.1,
        placeholder_height(def, &metas),
        footprint.d as f32 - 0.1,
    );
    // Pick by the model's bounds, but never smaller than a thin footprint
    // slab, so flat things like pads can still be clicked.
    let (min, max) = match metas.get(&def.id) {
        Some(meta) => (meta.bounds.min(), meta.bounds.max()),
        None => (
            Vec3::new(-size.x * 0.5, 0.0, -size.z * 0.5),
            Vec3::new(size.x * 0.5, size.y, size.z * 0.5),
        ),
    };
    commands.entity(add.entity).insert(Pickable3d::new(
        min.min(Vec3::new(-size.x * 0.5, 0.0, -size.z * 0.5)),
        max.max(Vec3::new(size.x * 0.5, 0.05, size.z * 0.5)),
        PickKind::Object,
    ));
    models.attach(&mut commands, add.entity, &def.model_path(), &def.id, size);
}
