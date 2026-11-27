//! Stairs between levels. A stairs object (one column wide or more) is
//! drawn like any other, but its materials are swapped for ones that cut it
//! away above a height, so while its own level is selected it stops at the
//! ceiling, as walls and everything else of the hidden level above do. With
//! the level above selected it is drawn whole. The cut applies to the
//! shadow and depth passes too, so the hidden part throws no shadow.
//!
//! A wall standing alongside the flight (see
//! `protocol::build::StairsLayout::side_edges`) straddles its grid line and
//! reaches a tenth of a metre over the flight, where the model has its own
//! side panel. On that side the model is cut away at the wall's face, so
//! the wall becomes the side of the flight instead of the two overlapping.
//!
//! Each stairs object has its own copies of its materials, since each has
//! its own sides to cut; there are never many stairs.

use std::collections::HashMap;

use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;
use camera::ViewLevel;
use grid::{ChunkChanged, Grid};
use protocol::build::{PlacedObject, StairsLayout, StairsSide};
use protocol::coords::{WALL_THICKNESS, level_floor_y};
use protocol::defs::{GameData, ObjectKind};

/// The shader's asset path.
pub const CUT_SHADER: &str = "embedded://view/shaders/cut.wesl";
/// The prepass and shadow shader's asset path.
pub const CUT_PREPASS_SHADER: &str = "embedded://view/shaders/cut_prepass.wesl";

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct CutExtension {
    /// x: the height in world space above which nothing is drawn.
    #[uniform(100)]
    pub cut: Vec4,
    /// A side cut away for a wall: xy the outward normal on the ground,
    /// z the plane's offset, w 1 when in use.
    #[uniform(100)]
    pub clip_a: Vec4,
    #[uniform(100)]
    pub clip_b: Vec4,
}

impl MaterialExtension for CutExtension {
    fn fragment_shader() -> ShaderRef {
        CUT_SHADER.into()
    }

    fn prepass_fragment_shader() -> ShaderRef {
        CUT_PREPASS_SHADER.into()
    }
}

pub type CutMaterial = ExtendedMaterial<StandardMaterial, CutExtension>;

/// On an object drawn cut at the ceiling of the selected level.
#[derive(Component, Debug)]
pub struct CutAtCeiling;

/// The sides of one stairs object cut away for walls, as the shader's two
/// clip planes.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct StairSides {
    pub clip_a: Vec4,
    pub clip_b: Vec4,
}

/// Cut copies of the materials of cut objects.
#[derive(Resource, Default)]
pub struct CutMaterials {
    by_source: HashMap<(AssetId<StandardMaterial>, Entity), Handle<CutMaterial>>,
    /// The cut height every copy has.
    pub height: f32,
}

/// The height to cut at for the selected level: just under the floor of the
/// level above it. Nothing is cut with the top level selected.
pub fn cut_height(view: &ViewLevel) -> f32 {
    if view.current >= view.max {
        f32::MAX
    } else {
        level_floor_y(view.current + 1) + 0.02
    }
}

/// The clip plane for one long side of a flight: everything past the face
/// of a wall on that side's grid line.
pub fn side_plane(layout: &StairsLayout, side: StairsSide) -> Option<Vec4> {
    let edge = layout.side_edges(side).next()?;
    let out = layout.side_step(side).as_vec2();
    let line = edge.center();
    let offset = Vec2::new(line.x, line.z).dot(out) - WALL_THICKNESS * 0.5;
    Some(Vec4::new(out.x, out.y, offset, 1.0))
}

/// Which sides of a flight have a wall alongside, as clip planes.
pub fn stair_sides(layout: &StairsLayout, grid: &Grid) -> StairSides {
    let plane = |side: StairsSide| {
        let walled = layout.side_edges(side).any(|edge| grid.has_wall(edge));
        if walled {
            side_plane(layout, side).unwrap_or(Vec4::ZERO)
        } else {
            Vec4::ZERO
        }
    };
    StairSides {
        clip_a: plane(StairsSide::Left),
        clip_b: plane(StairsSide::Right),
    }
}

/// Marks stairs to be cut.
pub(crate) fn mark_stairs(
    add: On<Add<PlacedObject>>,
    mut commands: Commands,
    objects: Query<&PlacedObject>,
    data: Res<GameData>,
) {
    let Ok(object) = objects.get(add.entity) else {
        return;
    };
    if data
        .object(&object.def)
        .is_some_and(|def| def.kind == ObjectKind::Stairs)
    {
        commands
            .entity(add.entity)
            .insert((CutAtCeiling, StairSides::default()));
    }
}

/// Keeps each flight's cut sides in step with the walls beside it.
pub(crate) fn update_stair_sides(
    grid: Res<Grid>,
    mut changed: MessageReader<ChunkChanged>,
    mut stairs: Query<(Ref<PlacedObject>, &mut StairSides)>,
) {
    let grid_changed = changed.read().count() > 0;
    for (object, mut sides) in &mut stairs {
        if !grid_changed && !object.is_added() {
            continue;
        }
        let next = stair_sides(&StairsLayout::of(&object), &grid);
        sides.set_if_neq(next);
    }
}

/// Swaps the materials of meshes that appear under a cut object.
pub(crate) fn swap_cut_materials(
    mut commands: Commands,
    added: Query<(Entity, &MeshMaterial3d<StandardMaterial>), Added<MeshMaterial3d<StandardMaterial>>>,
    parents: Query<&ChildOf>,
    cut: Query<&StairSides, With<CutAtCeiling>>,
    standard: Res<Assets<StandardMaterial>>,
    mut materials: ResMut<Assets<CutMaterial>>,
    mut cache: ResMut<CutMaterials>,
) {
    for (entity, material) in &added {
        let Some((owner, sides)) = parents
            .iter_ancestors(entity)
            .take(8)
            .find_map(|ancestor| cut.get(ancestor).ok().map(|s| (ancestor, *s)))
        else {
            continue;
        };
        let height = cache.height;
        let handle = cache
            .by_source
            .entry((material.0.id(), owner))
            .or_insert_with(|| {
                let mut base = standard.get(&material.0).cloned().unwrap_or_default();
                // Masked, so the prepass and shadow pass run the cut too.
                if base.alpha_mode == AlphaMode::Opaque {
                    base.alpha_mode = AlphaMode::Mask(0.5);
                }
                materials.add(CutMaterial {
                    base,
                    extension: CutExtension {
                        cut: Vec4::new(height, 0.0, 0.0, 0.0),
                        clip_a: sides.clip_a,
                        clip_b: sides.clip_b,
                    },
                })
            })
            .clone();
        commands
            .entity(entity)
            .remove::<MeshMaterial3d<StandardMaterial>>()
            .insert(MeshMaterial3d(handle));
    }
}

/// Moves the cut when the selected level changes, and the side cuts when
/// walls go up or come down beside a flight.
pub(crate) fn update_cut_height(
    view: Res<ViewLevel>,
    sides: Query<(Entity, Ref<StairSides>)>,
    mut cache: ResMut<CutMaterials>,
    mut materials: ResMut<Assets<CutMaterial>>,
) {
    let height = cut_height(&view);
    let height_changed = cache.height != height;
    cache.height = height;
    let moved: Vec<(Entity, StairSides)> = sides
        .iter()
        .filter(|(_, s)| s.is_changed())
        .map(|(e, s)| (e, *s))
        .collect();
    cache.by_source.retain(|(_, owner), _| sides.contains(*owner));
    if !height_changed && moved.is_empty() {
        return;
    }
    for ((_, owner), handle) in &cache.by_source {
        let side = moved.iter().find(|(e, _)| e == owner).map(|(_, s)| *s);
        if !height_changed && side.is_none() {
            continue;
        }
        if let Some(mut material) = materials.get_mut(handle) {
            material.extension.cut.x = height;
            if let Some(side) = side {
                material.extension.clip_a = side.clip_a;
                material.extension.clip_b = side.clip_b;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::build::WallId;
    use protocol::coords::{Rotation, TilePos};
    use protocol::defs::{Footprint, ObjectLayer};

    #[test]
    fn cuts_at_the_ceiling_of_the_selected_level() {
        let view = ViewLevel { current: 0, max: 2 };
        assert!((cut_height(&view) - 3.02).abs() < 1e-5);
        let top = ViewLevel { current: 2, max: 2 };
        assert_eq!(cut_height(&top), f32::MAX);
    }

    #[test]
    fn a_wall_alongside_cuts_that_side_at_its_face() {
        let object = PlacedObject {
            def: "stairs".into(),
            origin: TilePos::new(10, 10, 0),
            rotation: Rotation::default(),
            size: Footprint::new(1, 4),
            layer: ObjectLayer::Standard,
            owner: None,
        };
        let layout = StairsLayout::of(&object);
        let mut grid = Grid::default();
        assert_eq!(stair_sides(&layout, &grid), StairSides::default());
        let edge = layout.side_edges(StairsSide::Left).next().unwrap();
        grid.set_wall(edge, WallId(1));
        let sides = stair_sides(&layout, &grid);
        assert_eq!(sides.clip_b, Vec4::ZERO);
        assert_eq!(sides.clip_a.w, 1.0);
        // The plane is a tenth of a metre inside the grid line.
        let line = edge.center();
        let normal = Vec2::new(sides.clip_a.x, sides.clip_a.y);
        let at_line = Vec2::new(line.x, line.z).dot(normal);
        assert!((at_line - sides.clip_a.z - 0.1).abs() < 1e-5);
    }
}
