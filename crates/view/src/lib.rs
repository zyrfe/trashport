//! Drawing the replicated world: floors and walls meshed per chunk (with the
//! `wall_post` model merged in at corners, ends and junctions), placed
//! objects (models with placeholder fallback), [`peons`] (animated
//! characters glided between position updates), [`ships`] (landing and
//! lifting off from their phase ticks), [`labels`] over them (thought
//! bubbles, sold-out markers, "can't be reached" marks from the client's
//! own walkability map in [`reach`]), and the desert around them.
//!
//! To draw a new kind of replicated entity, add an observer on
//! `On<Add<YourComponent>>` that inserts a `Transform`, `Visibility` and
//! [`camera::LevelMember`], then calls [`ModelSpawner::attach`] for the model
//! or its placeholder, as [`objects`] does for `PlacedObject`. For an
//! animated character use [`ModelSpawner::attach_character`] and keep a
//! [`Gait`] up to date. Add a [`Pickable3d`] so the Select tool can pick it.
//! The server never runs this crate, so the observer only sees replicated
//! entities. Animate anything timed by ticks against [`SmoothTick`], not
//! `GameClock` directly, so it moves every frame.

pub mod batch;
pub mod blueprints;
pub mod carried;
pub mod characters;
pub mod clock;
mod fuel_gauge;
pub mod environment;
mod hatches;
pub mod hats;
pub mod labels;
pub mod litter;
pub mod mesh;
pub mod mess;
pub mod objects;
pub mod occlusion;
pub mod parts;
pub mod peons;
pub mod pests;
pub mod picking;
pub mod reach;
pub mod rooms;
pub mod ships;
pub mod sidecars;
pub mod stairs;
pub mod surface;

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;
use camera::LevelMember;
use grid::{ChunkChanged, Grid};
use protocol::coords::{ChunkKey, WALL_HEIGHT};
use protocol::defs::GameData;

pub use characters::{CharacterLibrary, CharacterRig, Gait};
pub use clock::SmoothTick;
pub use labels::{LabelShield, WorldAnchor, font, ui_font_source};
pub use objects::{
    ModelAssets, ModelScene, ModelSpawner, ModelVisual, placeholder_color, placeholder_height,
};
pub use parts::{ModelPart, ModelParts};
pub use peons::PeonVisual;
pub use picking::{PickKind, Pickable3d};
pub use ships::{ShipPose, ShipVisual, ship_pose};

pub struct ViewPlugin;

impl Plugin for ViewPlugin {
    fn build(&self, app: &mut App) {
        carried::register(app);
        bevy::asset::embedded_asset!(app, "shaders/surface.wesl");
        bevy::asset::embedded_asset!(app, "shaders/cut.wesl");
        bevy::asset::embedded_asset!(app, "shaders/cut_prepass.wesl");
        app.add_plugins((
            MaterialPlugin::<surface::SurfaceMaterial>::default(),
            MaterialPlugin::<stairs::CutMaterial>::default(),
        ))
        .init_resource::<stairs::CutMaterials>()
        .add_observer(stairs::mark_stairs)
        .add_observer(surface::mark_grime_surfaces)
            .init_resource::<ModelAssets>()
            .init_resource::<ChunkVisuals>()
            .init_resource::<batch::ModelTemplates>()
            .init_resource::<surface::Surfaces>()
            .init_resource::<surface::TileOverlay>()
            .init_resource::<litter::LitterVisuals>()
            .init_resource::<mess::StaffBadges>()
            .init_resource::<mess::ObjectMarkers>()
            .init_resource::<mess::MessEffects>()
            .init_resource::<WallDisplay>()
            .init_resource::<CharacterLibrary>()
            .init_resource::<ModelParts>()
            .init_resource::<SmoothTick>()
            .init_resource::<Time<clock::AnimationTime>>()
            .add_systems(PreUpdate, clock::advance_animation_time)
            .init_resource::<sidecars::Sidecars>()
            .init_resource::<ships::ShipEffects>()
            .init_resource::<labels::Bubbles>()
            .init_resource::<labels::LabelShield>()
            .init_resource::<labels::StockMarkers>()
            .init_resource::<peons::PassengerRing>()
            .init_resource::<rooms::RoomHighlight>()
            .init_resource::<rooms::RoomLabels>()
            .init_resource::<reach::Unreachable>()
            .init_resource::<reach::ClientNav>()
            .init_resource::<reach::ReachMarkers>()
            .add_observer(reach::queue_inserted_object)
            .add_observer(reach::queue_discarded_object)
            .add_observer(objects::position_object)
            .add_observer(objects::add_object_visual)
            .add_observer(blueprints::add_blueprint_visual)
            .init_resource::<blueprints::BlueprintAssets>()
            .add_observer(peons::add_peon_visual)
            .add_observer(ships::add_ship_visual)
            .add_observer(pests::add_nest_visual)
            .add_observer(characters::mark_instance_ready)
            .add_observer(hats::dress_character)
            .add_observer(fuel_gauge::bind_needle)
            .add_systems(Update, fuel_gauge::update_needles)
            .add_systems(Startup, (environment::setup_lighting, setup_materials))
            .add_systems(
                Update,
                (
                    clock::advance_smooth_tick.in_set(ViewSystems::Clock),
                    environment::add_haze,
                    (surface::setup_surfaces, environment::build_terrain).chain(),
                    surface::apply_overlay_flag.after(surface::setup_surfaces),
                    surface::update_field_textures.after(surface::setup_surfaces),
                    (rooms::update_room_textures, rooms::apply_room_highlight)
                        .after(surface::setup_surfaces),
                    litter::update_litter.after(parts::extract_parts),
                    toggle_low_walls,
                    remesh_chunks
                        .after(surface::setup_surfaces)
                        .after(parts::extract_parts),
                    parts::extract_parts,
                    blueprints::draw_blueprint_models.after(parts::extract_parts),
                    pests::update_nests,
                    reach::update_reachability,
                    (
                        stairs::update_stair_sides,
                        stairs::update_cut_height,
                        stairs::swap_cut_materials,
                    )
                        .chain(),
                    surface::swap_surface_materials.after(surface::setup_surfaces),
                    (peons::move_peons, ships::fly_ships, pests::move_critters)
                        .in_set(ViewSystems::Motion),
                    hatches::move_hatches.after(ViewSystems::Motion),
                    (
                        labels::update_thought_bubbles,
                        labels::update_stock_markers,
                        mess::update_staff_badges,
                        mess::update_object_markers,
                        mess::animate_breakdowns,
                        reach::update_reach_markers.after(reach::update_reachability),
                        rooms::update_room_labels,
                        rooms::restroom_signs,
                        labels::place_anchors,
                    )
                        .chain()
                        .after(ViewSystems::Animate)
                        .after(camera::CameraSystems),
                    (
                        characters::build_graphs,
                        characters::link_rigs,
                        characters::drive_rigs,
                        mess::sway_working_staff,
                        clock::pause_animations,
                    )
                        .chain()
                        .in_set(ViewSystems::Animate),
                ),
            )
            .configure_sets(
                Update,
                (
                    ViewSystems::Clock,
                    ViewSystems::Motion,
                    ViewSystems::Animate,
                )
                    .chain(),
            );
    }
}

/// Ordering of the view's per-frame work.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ViewSystems {
    /// Advances [`SmoothTick`].
    Clock,
    /// Moves drawn entities: peons, ships.
    Motion,
    /// Drives character animation from the motion just computed.
    Animate,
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
pub struct ChunkVisuals {
    chunks: HashMap<ChunkKey, ChunkVisual>,
    /// Chunks waiting to be meshed until the surfaces exist.
    pending: HashSet<ChunkKey>,
}

#[derive(Default)]
struct ChunkVisual {
    floor: Option<Entity>,
    walls: Option<Entity>,
    /// Parent of the merged wall panel and post meshes.
    models: Option<Entity>,
    hatches: hatches::ChunkHatches,
}

/// The model drawn at wall corners, ends and junctions.
pub const WALL_POST_MODEL: &str = "models/structures/wall_post.glb";
/// Corrugated metal with a stripe, one tile long.
pub const WALL_PANEL_MODEL: &str = "models/structures/wall_panel.glb";

/// The model a wall type is drawn with, from its `model` in `walls.ron`, if
/// any: the corrugated panel, the doorway's frame. Other types are plain
/// slabs in the type's colour.
pub fn wall_model(def: &protocol::defs::WallDef) -> Option<String> {
    def.model
        .as_ref()
        .map(|model| format!("models/structures/{model}.glb"))
}

fn toggle_low_walls(
    keys: Res<ButtonInput<KeyCode>>,
    captured: Res<camera::KeyboardCaptured>,
    mut display: ResMut<WallDisplay>,
    grid: Res<Grid>,
    mut changed: MessageWriter<ChunkChanged>,
) {
    if keys.just_pressed(KeyCode::KeyV) && !captured.0 {
        display.low = !display.low;
        for (key, _) in grid.chunks() {
            changed.write(ChunkChanged(key));
        }
    }
}

/// Rebuilds the meshes of changed chunks and their neighbours, whose corner
/// posts can depend on them. Wall panels and posts use their models, merged
/// into one mesh per material per chunk, once the models have loaded; until
/// then walls are plain slabs.
fn remesh_chunks(
    mut commands: Commands,
    mut changed: MessageReader<ChunkChanged>,
    grid: Res<Grid>,
    data: Res<GameData>,
    display: Res<WallDisplay>,
    material: Res<GridMaterial>,
    surfaces: Res<surface::Surfaces>,
    root: Res<content::AssetsRoot>,
    asset_server: Res<AssetServer>,
    mut parts: ResMut<ModelParts>,
    mut templates: ResMut<batch::ModelTemplates>,
    mut visuals: ResMut<ChunkVisuals>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut seen_generation: Local<Option<u32>>,
    mut files: Local<HashMap<String, bool>>,
) {
    let mut template = |path: &str| {
        let exists = *files
            .entry(path.to_owned())
            .or_insert_with(|| root.join(path).is_file());
        if !exists {
            return None;
        }
        templates
            .get_or_load(&mut parts, &asset_server, &meshes, path)
            .filter(|t| !t.is_empty())
    };
    let post = template(WALL_POST_MODEL);
    // Each wall type's model, by wall id.
    let panels: HashMap<protocol::build::WallId, std::sync::Arc<batch::ModelTemplate>> = data
        .wall_ids()
        .filter_map(|id| {
            let path = data.wall(id).and_then(wall_model)?;
            Some((id, template(&path)?))
        })
        .collect();
    let visuals = &mut *visuals;
    // When a model arrives, redraw every chunk with it.
    if *seen_generation != Some(parts.generation) {
        *seen_generation = Some(parts.generation);
        visuals.pending.extend(visuals.chunks.keys().copied());
    }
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
            if grid.chunk(neighbour).is_some() || visuals.chunks.contains_key(&neighbour) {
                visuals.pending.insert(neighbour);
            }
        }
    }
    if !surfaces.ready() || visuals.pending.is_empty() {
        return;
    }
    let has_model = |wall: protocol::build::WallId| panels.contains_key(&wall);
    let height = display.height();
    for key in std::mem::take(&mut visuals.pending) {
        let floor = mesh::floor_mesh(&grid, &data, key);
        let layout = mesh::wall_layout(&grid, &data, key, height, post.is_some(), &has_model);
        let visual = visuals.chunks.entry(key).or_default();
        visual.hatches.sync(&mut commands, &asset_server, &data, &grid, &layout.hatches, height);
        // Floors, in the level's surface material.
        if floor.is_empty() {
            if let Some(entity) = visual.floor.take() {
                commands.entity(entity).despawn();
            }
        } else {
            let handle = meshes.add(floor.build());
            match visual.floor {
                Some(entity) => {
                    commands.entity(entity).insert(Mesh3d(handle));
                }
                None => {
                    let Some(floor_material) = surfaces.floor(key.level) else {
                        continue;
                    };
                    visual.floor = Some(
                        commands
                            .spawn((
                                Mesh3d(handle),
                                MeshMaterial3d(floor_material),
                                Transform::IDENTITY,
                                Visibility::default(),
                                LevelMember(key.level),
                            ))
                            .id(),
                    );
                }
            }
        }
        // Plain slab walls and fillers.
        if layout.slabs.is_empty() {
            if let Some(entity) = visual.walls.take() {
                commands.entity(entity).despawn();
            }
        } else {
            let handle = meshes.add(layout.slabs.build());
            match visual.walls {
                Some(entity) => {
                    commands.entity(entity).insert(Mesh3d(handle));
                }
                None => {
                    visual.walls = Some(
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
        // Panels and posts, merged.
        if let Some(entity) = visual.models.take() {
            commands.entity(entity).despawn();
        }
        let mut batch = batch::Batcher::default();
        if let Some(post) = &post {
            // The model is a full-height post; squash it for low walls.
            let scale = Vec3::new(1.0, height / WALL_HEIGHT, 1.0);
            for at in &layout.posts {
                batch.add(post, &Transform::from_translation(*at).with_scale(scale));
            }
        }
        for (edge, wall) in &layout.panels {
            if let Some(panel) = panels.get(wall) {
                batch.add(panel, &mesh::panel_transform(*edge, height));
            }
        }
        if !batch.is_empty() {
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
                    ChildOf(parent),
                ));
            }
            visual.models = Some(parent);
        }
    }
}
