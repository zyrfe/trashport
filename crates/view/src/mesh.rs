//! Generated meshes for floors and walls, built per chunk from the grid.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::Indices;
use bevy::prelude::*;
use bevy::render::render_resource::PrimitiveTopology;
use grid::Grid;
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
    indices: Vec<u32>,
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
        let color = data
            .floor(protocol::build::FloorId(floor))
            .map_or([0.6, 0.6, 0.6, 1.0], |def| linear(def.color));
        // A faint checker so the tiles read.
        let color = shade(
            color,
            if (tile.x + tile.z) % 2 == 0 {
                1.0
            } else {
                0.94
            },
        );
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
    let mut mesh = MeshBuilder::default();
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
            mesh.cuboid(
                Vec3::new(at.x - half, base, at.z - half),
                Vec3::new(at.x + half, base + height, at.z + half),
                color_of(edge),
                Faces::NO_BOTTOM,
            );
        }
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::build::{FloorId, WallId};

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
    }
}
