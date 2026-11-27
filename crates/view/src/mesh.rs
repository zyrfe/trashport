//! Generated meshes for floors and walls, built per chunk from the grid.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::Indices;
use bevy::prelude::*;
use bevy::render::render_resource::PrimitiveTopology;
use grid::Grid;
use protocol::build::WallId;
use protocol::coords::{
    CHUNK_SIZE, ChunkKey, Edge, EdgeAxis, TilePos, Vertex, WALL_THICKNESS, level_floor_y,
};
use protocol::defs::GameData;

/// Top of a floor slab above its level's floor height.
pub const FLOOR_TOP: f32 = 0.06;
/// Depth of an upper floor slab below its level's floor height.
pub const UPPER_SLAB_DEPTH: f32 = 0.25;

/// Collects vertex-coloured triangles.
#[derive(Default)]
pub struct MeshBuilder {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
    /// Written into `uv.x` of every vertex added from now on. Floors use it
    /// to tell the surface shader which pattern to draw.
    pub tag: f32,
}

/// Which faces of a box to emit.
#[derive(Clone, Copy, Debug)]
pub struct Faces {
    pub top: bool,
    pub bottom: bool,
    pub pos_x: bool,
    pub neg_x: bool,
    pub pos_z: bool,
    pub neg_z: bool,
}

impl Faces {
    pub const ALL: Faces = Faces {
        top: true,
        bottom: true,
        pos_x: true,
        neg_x: true,
        pos_z: true,
        neg_z: true,
    };
    pub const NO_BOTTOM: Faces = Faces {
        bottom: false,
        ..Faces::ALL
    };
}

impl MeshBuilder {
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    /// A quad whose corners run counter-clockwise seen from the `normal` side.
    pub fn quad(&mut self, corners: [Vec3; 4], normal: Vec3, color: [f32; 4]) {
        self.quad_colored(corners, normal, [color; 4]);
    }

    /// A quad with a colour per corner.
    pub fn quad_colored(&mut self, corners: [Vec3; 4], normal: Vec3, colors: [[f32; 4]; 4]) {
        let base = self.positions.len() as u32;
        for (corner, color) in corners.into_iter().zip(colors) {
            self.positions.push(corner.to_array());
            self.normals.push(normal.to_array());
            self.colors.push(color);
            self.uvs.push([self.tag, 0.0]);
        }
        self.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// An axis-aligned box.
    pub fn cuboid(&mut self, min: Vec3, max: Vec3, color: [f32; 4], faces: Faces) {
        let (a, b) = (min, max);
        if faces.top {
            self.quad(
                [
                    Vec3::new(a.x, b.y, b.z),
                    Vec3::new(b.x, b.y, b.z),
                    Vec3::new(b.x, b.y, a.z),
                    Vec3::new(a.x, b.y, a.z),
                ],
                Vec3::Y,
                color,
            );
        }
        if faces.bottom {
            self.quad(
                [
                    Vec3::new(a.x, a.y, a.z),
                    Vec3::new(b.x, a.y, a.z),
                    Vec3::new(b.x, a.y, b.z),
                    Vec3::new(a.x, a.y, b.z),
                ],
                Vec3::NEG_Y,
                color,
            );
        }
        // Sides are a touch darker, as if lit less from above.
        let side = shade(color, 0.9);
        if faces.pos_x {
            self.quad(
                [
                    Vec3::new(b.x, a.y, b.z),
                    Vec3::new(b.x, a.y, a.z),
                    Vec3::new(b.x, b.y, a.z),
                    Vec3::new(b.x, b.y, b.z),
                ],
                Vec3::X,
                side,
            );
        }
        if faces.neg_x {
            self.quad(
                [
                    Vec3::new(a.x, a.y, a.z),
                    Vec3::new(a.x, a.y, b.z),
                    Vec3::new(a.x, b.y, b.z),
                    Vec3::new(a.x, b.y, a.z),
                ],
                Vec3::NEG_X,
                side,
            );
        }
        if faces.pos_z {
            self.quad(
                [
                    Vec3::new(a.x, a.y, b.z),
                    Vec3::new(b.x, a.y, b.z),
                    Vec3::new(b.x, b.y, b.z),
                    Vec3::new(a.x, b.y, b.z),
                ],
                Vec3::Z,
                side,
            );
        }
        if faces.neg_z {
            self.quad(
                [
                    Vec3::new(b.x, a.y, a.z),
                    Vec3::new(a.x, a.y, a.z),
                    Vec3::new(a.x, b.y, a.z),
                    Vec3::new(b.x, b.y, a.z),
                ],
                Vec3::NEG_Z,
                side,
            );
        }
    }

    pub fn build(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs)
        .with_inserted_indices(Indices::U32(self.indices))
    }
}

pub fn shade(color: [f32; 4], factor: f32) -> [f32; 4] {
    [
        color[0] * factor,
        color[1] * factor,
        color[2] * factor,
        color[3],
    ]
}

/// Linear RGBA from sRGB bytes, for vertex colours.
pub fn linear(rgb: (u8, u8, u8)) -> [f32; 4] {
    LinearRgba::from(Color::srgb_u8(rgb.0, rgb.1, rgb.2)).to_f32_array()
}

/// The floor slabs of one chunk. Faces between two floored tiles are skipped.
pub fn floor_mesh(grid: &Grid, data: &GameData, key: ChunkKey) -> MeshBuilder {
    let mut mesh = MeshBuilder::default();
    let Some(chunk) = grid.chunk(key) else {
        return mesh;
    };
    let base = level_floor_y(key.level);
    let bottom = if key.level == 0 {
        base
    } else {
        base - UPPER_SLAB_DEPTH
    };
    for (index, &floor) in chunk.layer(grid::Layer::Floor).iter().enumerate() {
        if floor == 0 {
            continue;
        }
        let tile = key.tile(index);
        let def = data.floor(protocol::build::FloorId(floor));
        let color = def.map_or([0.6, 0.6, 0.6, 1.0], |def| linear(def.color));
        // The surface shader draws the joints and variation for the type.
        mesh.tag = def.map_or(2.0, |def| crate::surface::floor_pattern(&def.id));
        let open = |dx, dz| !grid.has_floor(tile.offset(dx, dz));
        mesh.cuboid(
            Vec3::new(tile.x as f32, bottom, tile.z as f32),
            Vec3::new(tile.x as f32 + 1.0, base + FLOOR_TOP, tile.z as f32 + 1.0),
            color,
            Faces {
                top: true,
                bottom: key.level > 0,
                pos_x: open(1, 0),
                neg_x: open(-1, 0),
                pos_z: open(0, 1),
                neg_z: open(0, -1),
            },
        );
    }
    mesh
}

/// The walls of one chunk: a segment per wall edge, shortened at both ends,
/// and a post at every corner where walls meet, so runs, corners and
/// T-junctions join cleanly.
pub fn wall_mesh(grid: &Grid, data: &GameData, key: ChunkKey, height: f32) -> MeshBuilder {
    wall_meshes(grid, data, key, height, false).0
}

/// Like [`wall_mesh`], but with `model_posts` the corners, ends and
/// junctions are left out of the mesh and returned as positions instead, for
/// drawing the `wall_post` model there. Straight joints keep a plain filler.
pub fn wall_meshes(
    grid: &Grid,
    data: &GameData,
    key: ChunkKey,
    height: f32,
    model_posts: bool,
) -> (MeshBuilder, Vec<Vec3>) {
    let layout = wall_layout(grid, data, key, height, model_posts, &|_| false);
    (layout.slabs, layout.posts)
}

/// How one chunk's walls are drawn.
#[derive(Default)]
pub struct WallLayout {
    /// Walls drawn as plain slabs, and fillers at straight joints.
    pub slabs: MeshBuilder,
    /// Where the post model stands: corners, ends and junctions.
    pub posts: Vec<Vec3>,
    /// Edges drawn with their wall type's model, such as the corrugated panel.
    pub panels: Vec<(Edge, WallId)>,
    /// Edges whose moving hatch leaves are drawn separately from the frame.
    pub hatches: Vec<(Edge, WallId)>,
}

/// Lays out a chunk's walls. Walls whose type `has_model` are returned as
/// panels instead of slabs; with `model_posts`, corners, ends and junctions
/// are returned as post positions. A straight joint between two panels needs
/// nothing, since panels tile end to end; any other straight joint gets a
/// plain filler.
pub fn wall_layout(
    grid: &Grid,
    data: &GameData,
    key: ChunkKey,
    height: f32,
    model_posts: bool,
    has_model: &dyn Fn(WallId) -> bool,
) -> WallLayout {
    let mut layout = WallLayout::default();
    let mesh = &mut layout.slabs;
    let half = WALL_THICKNESS * 0.5;
    let base = level_floor_y(key.level);
    let color_of = |edge: Edge| {
        data.wall(grid.wall(edge))
            .map_or([0.8, 0.8, 0.8, 1.0], |def| linear(def.color))
    };
    if let Some(chunk) = grid.chunk(key) {
        for layer in [grid::Layer::WallNorth, grid::Layer::WallWest] {
            for (index, &wall) in chunk.layer(layer).iter().enumerate() {
                if wall == 0 {
                    continue;
                }
                let tile = key.tile(index);
                let (edge, min, max) = match layer {
                    grid::Layer::WallNorth => (
                        tile.north_edge(),
                        Vec3::new(tile.x as f32 + half, base, tile.z as f32 - half),
                        Vec3::new(
                            tile.x as f32 + 1.0 - half,
                            base + height,
                            tile.z as f32 + half,
                        ),
                    ),
                    _ => (
                        tile.west_edge(),
                        Vec3::new(tile.x as f32 - half, base, tile.z as f32 + half),
                        Vec3::new(
                            tile.x as f32 + half,
                            base + height,
                            tile.z as f32 + 1.0 - half,
                        ),
                    ),
                };
                if data.wall(WallId(wall)).is_some_and(|def| def.hatch_panel.is_some()) {
                    layout.hatches.push((edge, WallId(wall)));
                }
                if has_model(WallId(wall)) {
                    layout.panels.push((edge, WallId(wall)));
                    continue;
                }
                let faces = match edge.axis {
                    EdgeAxis::X => Faces {
                        pos_x: false,
                        neg_x: false,
                        ..Faces::NO_BOTTOM
                    },
                    EdgeAxis::Z => Faces {
                        pos_z: false,
                        neg_z: false,
                        ..Faces::NO_BOTTOM
                    },
                };
                mesh.cuboid(min, max, color_of(edge), faces);
            }
        }
    }
    // Posts at corners this chunk owns, plus corners on its far edges whose
    // owning chunk does not exist and so will not draw them.
    let origin = key.origin();
    for dz in 0..=CHUNK_SIZE {
        for dx in 0..=CHUNK_SIZE {
            let vertex = Vertex::new(origin.x + dx, origin.z + dz, key.level);
            if (dx == CHUNK_SIZE || dz == CHUNK_SIZE)
                && grid
                    .chunk(TilePos::new(vertex.x, vertex.z, key.level).chunk())
                    .is_some()
            {
                continue;
            }
            let Some((edge, _)) = grid.walls_at(vertex).next() else {
                continue;
            };
            let at = vertex.world();
            let straight = is_straight_joint(grid, vertex);
            if model_posts && !straight {
                layout.posts.push(at);
                continue;
            }
            if straight && grid.walls_at(vertex).all(|(_, wall)| has_model(wall)) {
                continue;
            }
            mesh.cuboid(
                Vec3::new(at.x - half, base, at.z - half),
                Vec3::new(at.x + half, base + height, at.z + half),
                color_of(edge),
                Faces::NO_BOTTOM,
            );
        }
    }
    layout
}

/// Where a wall model stands on `edge`: centred on the edge, turned to run
/// along it, squashed to `height`. Every other panel is turned round so the
/// streaks and stains do not repeat in step.
pub fn panel_transform(edge: Edge, height: f32) -> Transform {
    let mut yaw = match edge.axis {
        EdgeAxis::X => 0.0,
        EdgeAxis::Z => std::f32::consts::FRAC_PI_2,
    };
    let hash = (edge.x.wrapping_mul(73_856_093) ^ edge.z.wrapping_mul(19_349_663)) as u32;
    if (hash >> 3) & 1 == 1 {
        yaw += std::f32::consts::PI;
    }
    Transform::from_translation(edge.center())
        .with_rotation(Quat::from_rotation_y(yaw))
        .with_scale(Vec3::new(1.0, height / protocol::coords::WALL_HEIGHT, 1.0))
}

/// Whether exactly two walls meet at `vertex` and they continue in a line.
pub fn is_straight_joint(grid: &Grid, vertex: Vertex) -> bool {
    // Edges come east, south, west, north.
    let present = vertex.edges().map(|edge| !grid.wall(edge).is_none());
    matches!(
        present,
        [true, false, true, false] | [false, true, false, true]
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::build::FloorId;

    #[test]
    fn floors_skip_shared_faces() {
        let mut grid = Grid::default();
        let data = GameData::default();
        grid.set_floor(TilePos::new(0, 0, 0), FloorId(1));
        grid.set_floor(TilePos::new(1, 0, 0), FloorId(1));
        let mesh = floor_mesh(&grid, &data, ChunkKey::new(0, 0, 0));
        // Two tops, and six outer sides; the shared side and bottoms are skipped.
        assert_eq!(mesh.indices.len(), (2 + 6) * 6);
    }

    #[test]
    fn walls_get_posts_at_every_corner() {
        let mut grid = Grid::default();
        let data = GameData::default();
        // An L: two edges along X and one along Z meeting at (2, 0).
        grid.set_wall(TilePos::new(0, 0, 0).north_edge(), WallId(1));
        grid.set_wall(TilePos::new(1, 0, 0).north_edge(), WallId(1));
        grid.set_wall(TilePos::new(2, 0, 0).west_edge(), WallId(1));
        let mesh = wall_mesh(&grid, &data, ChunkKey::new(0, 0, 0), 3.0);
        // Each segment: top and two long sides = 3 quads. Corners at (0,0),
        // (1,0), (2,0) and (2,1): 4 posts of 5 quads.
        assert_eq!(mesh.indices.len(), (3 * 3 + 4 * 5) * 6);
        // With model posts, the corner and the three ends become posts and
        // only the straight joint at (1, 0) keeps a filler.
        let (mesh, posts) = wall_meshes(&grid, &data, ChunkKey::new(0, 0, 0), 3.0, true);
        assert_eq!(mesh.indices.len(), (3 * 3 + 5) * 6);
        assert_eq!(posts.len(), 3);
    }

    #[test]
    fn panel_walls_leave_the_slabs_and_need_no_fillers() {
        let mut grid = Grid::default();
        let data = GameData::default();
        // A straight run of three panels: two straight joints, two ends.
        for x in 0..3 {
            grid.set_wall(TilePos::new(x, 0, 0).north_edge(), WallId(1));
        }
        let layout = wall_layout(
            &grid,
            &data,
            ChunkKey::new(0, 0, 0),
            3.0,
            true,
            &|wall| wall == WallId(1),
        );
        assert_eq!(layout.panels.len(), 3);
        assert_eq!(layout.posts.len(), 2);
        assert!(layout.slabs.is_empty());
        // A panel turns to run along a Z edge.
        let along_z = panel_transform(TilePos::new(4, 2, 0).west_edge(), 3.0);
        let end = along_z.transform_point(Vec3::new(0.5, 0.0, 0.0));
        assert!((end.x - 4.0).abs() < 1e-5, "{end}");
    }
}
