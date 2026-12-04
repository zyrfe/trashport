//! Drawing blueprints: work laid out and paid for, waiting for a
//! technician.
//!
//! Work to add is drawn in see-through blueprint blue: a floor tile as a
//! flat tile, a wall as a pane where it will stand, a doorway as its frame,
//! an object as its own model (or its placeholder box). Work to take away is drawn
//! in red over what is there: a floor tile, a wall, or a box round the
//! object to take apart. Every floor tile and wall shares one mesh and
//! material each, so thousands of them batch.

use std::collections::HashMap;

use bevy::prelude::*;
use camera::LevelMember;
use content::ModelMetas;
use protocol::build::{Blueprint, BlueprintWork, PlacedObject, footprint_center};
use protocol::coords::{Edge, EdgeAxis, WALL_HEIGHT, WALL_THICKNESS};
use protocol::defs::GameData;

use crate::objects::{ModelSpawner, placeholder_height};
use crate::parts::ModelParts;

/// Blueprint blue, for work to add.
const PLAN: Color = Color::srgb(0.3, 0.62, 1.0);
/// Red, for work to take away.
const REMOVE: Color = Color::srgb(1.0, 0.28, 0.2);

/// The meshes and materials every blueprint shares.
#[derive(Resource)]
pub struct BlueprintAssets {
    tile: Handle<Mesh>,
    wall: Handle<Mesh>,
    cube: Handle<Mesh>,
    plan: Handle<StandardMaterial>,
    plan_wall: Handle<StandardMaterial>,
    remove: Handle<StandardMaterial>,
    /// See-through blue copies of model materials, by the original.
    tinted: HashMap<AssetId<StandardMaterial>, Handle<StandardMaterial>>,
}

fn see_through(color: Color, alpha: f32) -> StandardMaterial {
    StandardMaterial {
        base_color: color.with_alpha(alpha),
        emissive: color.to_linear() * 0.25,
        alpha_mode: AlphaMode::Blend,
        perceptual_roughness: 0.9,
        ..default()
    }
}

impl FromWorld for BlueprintAssets {
    fn from_world(world: &mut World) -> Self {
        let mut meshes = world.resource_mut::<Assets<Mesh>>();
        let tile = meshes.add(Plane3d::default().mesh().size(0.94, 0.94));
        // Along X; turned for walls along Z.
        let wall = meshes.add(Cuboid::new(1.0, WALL_HEIGHT, WALL_THICKNESS));
        let cube = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
        let mut materials = world.resource_mut::<Assets<StandardMaterial>>();
        Self {
            tile,
            wall,
            cube,
            plan: materials.add(see_through(PLAN, 0.38)),
            plan_wall: materials.add(see_through(PLAN, 0.3)),
            remove: materials.add(see_through(REMOVE, 0.4)),
            tinted: HashMap::new(),
        }
    }
}

/// A blueprint whose model is drawn once its parts have loaded.
#[derive(Component)]
pub struct BlueprintModel {
    path: String,
    drawn: bool,
}

pub(crate) fn add_blueprint_visual(
    add: On<Add<Blueprint>>,
    mut commands: Commands,
    blueprints: Query<&Blueprint>,
    data: Res<GameData>,
    metas: Res<ModelMetas>,
    assets: Res<BlueprintAssets>,
    mut models: ModelSpawner,
) {
    let Ok(blueprint) = blueprints.get(add.entity) else {
        return;
    };
    let level = blueprint.work.level();
    let mut entity = commands.entity(add.entity);
    entity.insert((Visibility::default(), LevelMember(level)));
    match &blueprint.work {
        BlueprintWork::Floor { tile, floor } => {
            let material = if floor.is_none() {
                assets.remove.clone()
            } else {
                assets.plan.clone()
            };
            entity.insert((
                Transform::from_translation(tile.center() + Vec3::Y * 0.03),
                Mesh3d(assets.tile.clone()),
                MeshMaterial3d(material),
                bevy::light::NotShadowCaster,
            ));
        }
        BlueprintWork::Wall { edge, wall } => {
            if let Some(path) = data.wall(*wall).filter(|def| def.passable).and_then(crate::wall_model)
                && models.model_exists(&path)
            {
                entity.insert((
                    crate::mesh::panel_transform(*edge, WALL_HEIGHT),
                    BlueprintModel { path, drawn: false },
                ));
            } else {
                entity.insert(wall_marker(*edge, wall.is_none(), &assets));
            }
        }
        BlueprintWork::MoveDoor { from, to, .. } => {
            entity.insert(Transform::default());
            entity.with_child(wall_marker(*from, true, &assets));
            entity.with_child(wall_marker(*to, false, &assets));
        }
        BlueprintWork::MoveObject { object, .. } | BlueprintWork::Object { object, .. } => {
            entity.insert(object_transform(object));
            let Some(def) = data.object(&object.def) else {
                return;
            };
            let footprint = def.footprint();
            entity.insert(crate::Pickable3d::new(
                Vec3::new(-(footprint.w as f32) * 0.5, 0.0, -(footprint.d as f32) * 0.5),
                Vec3::new(footprint.w as f32 * 0.5, placeholder_height(def, &metas), footprint.d as f32 * 0.5),
                crate::PickKind::Object,
            ));
            let path = def.model_path();
            if models.model_exists(&path) {
                entity.insert(BlueprintModel { path, drawn: false });
            } else {
                // No model: a blue box the size of its placeholder.
                let footprint = def.footprint();
                let height = placeholder_height(def, &metas);
                entity.with_child((
                    Mesh3d(assets.cube.clone()),
                    MeshMaterial3d(assets.plan.clone()),
                    Transform::from_xyz(0.0, height * 0.5, 0.0).with_scale(Vec3::new(
                        footprint.w as f32 - 0.1,
                        height,
                        footprint.d as f32 - 0.1,
                    )),
                    bevy::light::NotShadowCaster,
                ));
            }
        }
        BlueprintWork::Demolish { object } => {
            entity.insert(object_transform(object));
            let Some(def) = data.object(&object.def) else {
                return;
            };
            let footprint = def.footprint();
            let height = placeholder_height(def, &metas) + 0.1;
            entity.with_child((
                Mesh3d(assets.cube.clone()),
                MeshMaterial3d(assets.remove.clone()),
                Transform::from_xyz(0.0, height * 0.5, 0.0).with_scale(Vec3::new(
                    footprint.w as f32 + 0.04,
                    height,
                    footprint.d as f32 + 0.04,
                )),
                bevy::light::NotShadowCaster,
            ));
        }
    }
}

fn wall_marker(edge: Edge, removal: bool, assets: &BlueprintAssets) -> impl Bundle {
    let turn = match edge.axis {
        EdgeAxis::X => 0.0,
        EdgeAxis::Z => std::f32::consts::FRAC_PI_2,
    };
    let material = if removal { &assets.remove } else { &assets.plan_wall };
    (
        Transform::from_translation(edge.center() + Vec3::Y * (WALL_HEIGHT * 0.5))
            .with_rotation(Quat::from_rotation_y(turn))
            .with_scale(Vec3::new(1.0, 1.01, 1.15)),
        Mesh3d(assets.wall.clone()),
        MeshMaterial3d(material.clone()),
        bevy::light::NotShadowCaster,
    )
}

fn object_transform(object: &PlacedObject) -> Transform {
    Transform::from_translation(footprint_center(object.origin, object.size) + Vec3::Y * 0.01)
        .with_rotation(Quat::from_rotation_y(object.rotation.yaw()))
}

/// Draws planned objects and door frames in blueprint blue once their model loads.
pub(crate) fn draw_blueprint_models(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mut parts: ResMut<ModelParts>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut assets: ResMut<BlueprintAssets>,
    mut pending: Query<(Entity, &mut BlueprintModel)>,
) {
    for (entity, mut model) in &mut pending {
        if model.drawn {
            continue;
        }
        let Some(list) = parts.get_or_load(&asset_server, &model.path) else {
            continue;
        };
        model.drawn = true;
        for part in list.iter() {
            let material = assets
                .tinted
                .entry(part.material.id())
                .or_insert_with(|| {
                    let mut copy = materials.get(&part.material).cloned().unwrap_or_default();
                    let base = copy.base_color.to_linear().mix(&PLAN.to_linear(), 0.7);
                    copy.base_color = Color::from(base).with_alpha(0.5);
                    copy.emissive = PLAN.to_linear() * 0.3;
                    copy.alpha_mode = AlphaMode::Blend;
                    materials.add(copy)
                })
                .clone();
            commands.spawn((
                Mesh3d(part.mesh.clone()),
                MeshMaterial3d(material),
                part.transform,
                ChildOf(entity),
                bevy::light::NotShadowCaster,
            ));
        }
    }
}
