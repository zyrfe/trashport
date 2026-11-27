//! The material of floors and the ground: the standard material extended by
//! `shaders/surface.wesl` with subtle tile patterns, grime and the tile field
//! overlay.
//!
//! Grime is one shader approach for every floor and the ground: each level
//! has a data texture with one texel per tile (`Rg8Unorm`, the size of the
//! site), filled from the replicated grime field in red and whether the tile
//! is encrusted (from the crust field) in green. The shader reads it with
//! bilinear filtering through a small domain warp, so stages blend softly
//! across tiles instead of forming a checkerboard, and draws encrusted tiles
//! as a caked, cracked crust, unlike the dark grease of filthy ones. All
//! floor chunks of a level share one material, so they still batch. Only
//! chunks named by a change message are copied into the texture, and the
//! texture is uploaded at most a few times a second. A 512 by 512 level is
//! a 512 KB texture.
//!
//! The overlay works the same way with a second texture per level (`Rg8`:
//! value and coverage), filled from whichever [`OverlayChannel`] is chosen.

use std::collections::{HashMap, HashSet};

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Extent3d, TextureDimension, TextureFormat};
use bevy::shader::ShaderRef;
use camera::ViewLevel;
use fields::{FieldChunkChanged, Fields};
use protocol::coords::{CHUNK_AREA, ChunkKey, Level, TilePos};
use protocol::fields::FieldKind;
use protocol::grime::{GRIME_DUSTY, GRIME_FILTHY, GRIME_GRIMY, is_encrusted};
use protocol::site::Site;

/// The shader's asset path.
pub const SURFACE_SHADER: &str = "embedded://view/shaders/surface.wesl";

/// Grime stage thresholds as fractions of 255: dusty (scuffed), grimy
/// (dirty), filthy.
pub const DEFAULT_STAGES: [f32; 3] = [
    GRIME_DUSTY as f32 / 255.0,
    GRIME_GRIMY as f32 / 255.0,
    GRIME_FILTHY as f32 / 255.0,
];

/// Field textures are uploaded at most this often, in seconds.
const UPLOAD_INTERVAL: f32 = 0.2;

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct SurfaceExtension {
    /// Tiles the textures cover: min x, min z, size x, size z.
    #[uniform(100)]
    pub area: Vec4,
    /// Grime stage thresholds, 0..1.
    #[uniform(100)]
    pub stages: Vec4,
    /// x: floor patterns on, y: grime strength, z: overlay strength, w: spare.
    #[uniform(100)]
    pub flags: Vec4,
    /// Room tint: x strength (0 off), y extra while the room tool is out,
    /// z the selected room's tag or -1. See [`crate::rooms`].
    #[uniform(100)]
    pub rooms: Vec4,
    #[texture(101)]
    #[sampler(102)]
    pub grime: Handle<Image>,
    #[texture(103)]
    #[sampler(104)]
    pub overlay: Handle<Image>,
    /// One texel per tile: room colour, and the room's tag in alpha.
    #[texture(105)]
    pub rooms_texture: Handle<Image>,
}

impl MaterialExtension for SurfaceExtension {
    fn fragment_shader() -> ShaderRef {
        SURFACE_SHADER.into()
    }
}

pub type SurfaceMaterial = ExtendedMaterial<StandardMaterial, SurfaceExtension>;

/// The floor pattern drawn on a floor type, passed to the shader in `uv.x`.
pub fn floor_pattern(floor_id: &str) -> f32 {
    match floor_id {
        "concrete" => 1.0,
        "tiles" => 2.0,
        "metal" => 3.0,
        "linoleum" => 4.0,
        _ => 2.0,
    }
}

/// What the tile field overlay shows. Later channels (contamination, wear)
/// add a variant and a way to read it in [`OverlayChannel::value`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OverlayChannel {
    /// Grime plus litter.
    Cleanliness,
}

impl OverlayChannel {
    pub fn label(self) -> &'static str {
        match self {
            OverlayChannel::Cleanliness => "Cleanliness",
        }
    }

    /// The overlay value of a tile, 0 (fine) to 255 (bad), from its field
    /// values.
    pub fn value(self, fields: &TileFieldValues) -> u8 {
        match self {
            OverlayChannel::Cleanliness => {
                // A piece of rubbish counts like a dirty tile; three are filthy.
                let litter = (fields.litter as u32 * 70).min(255);
                (fields.grime as u32 + litter).min(255) as u8
            }
        }
    }
}

/// The per-tile field values an overlay channel can read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TileFieldValues {
    pub grime: u8,
    pub litter: u8,
}

/// The tile field overlay: which channel is shown, if any. Toggled from the
/// HUD and with O.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TileOverlay {
    pub channel: Option<OverlayChannel>,
}

/// Textures and materials of each level's surfaces.
#[derive(Resource, Default)]
pub struct Surfaces {
    /// Tiles covered, `(x, z)`, from the site.
    pub size: (i32, i32),
    pub levels: Vec<LevelSurface>,
    pub ground: Option<Handle<SurfaceMaterial>>,
    pub stages: [f32; 3],
    /// Grimy copies of the materials of ground-layer objects (landing pads),
    /// by source material and level.
    pub copies: HashMap<(AssetId<StandardMaterial>, Level), Handle<SurfaceMaterial>>,
}

/// On a ground-layer object such as a landing pad: a hard surface that holds
/// grime, so its model is drawn with the surface material too.
#[derive(Component, Clone, Copy, Debug)]
pub struct GrimeSurface {
    pub level: Level,
}

/// One level's textures and floor material.
pub struct LevelSurface {
    pub grime: Handle<Image>,
    pub overlay: Handle<Image>,
    /// Room colours and tags, see [`crate::rooms`].
    pub rooms: Handle<Image>,
    pub floor: Handle<SurfaceMaterial>,
}

impl Surfaces {
    pub fn ready(&self) -> bool {
        !self.levels.is_empty()
    }

    pub fn floor(&self, level: Level) -> Option<Handle<SurfaceMaterial>> {
        self.levels.get(level as usize).map(|l| l.floor.clone())
    }

    /// Index of a tile's texel, if it is inside the site.
    pub fn texel(&self, tile: TilePos) -> Option<usize> {
        let (w, d) = self.size;
        ((0..w).contains(&tile.x) && (0..d).contains(&tile.z))
            .then(|| (tile.z * w + tile.x) as usize)
    }
}

pub(crate) fn data_image(size: (i32, i32), format: TextureFormat, pixel: &[u8]) -> Image {
    let mut image = Image::new_fill(
        Extent3d {
            width: size.0.max(1) as u32,
            height: size.1.max(1) as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixel,
        format,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

/// The base material of floors: white, lit by vertex colours.
pub fn floor_base() -> StandardMaterial {
    StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.85,
        reflectance: 0.3,
        ..default()
    }
}

/// Builds every level's textures and materials when the site arrives.
pub(crate) fn setup_surfaces(
    site: Option<Res<Site>>,
    overlay: Res<TileOverlay>,
    mut surfaces: ResMut<Surfaces>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<SurfaceMaterial>>,
) {
    let Some(site) = site else { return };
    let size = (site.size_x, site.size_z);
    if surfaces.ready() && surfaces.size == size && surfaces.levels.len() == site.levels as usize
    {
        return;
    }
    if surfaces.stages == [0.0; 3] {
        surfaces.stages = DEFAULT_STAGES;
    }
    surfaces.size = size;
    surfaces.levels.clear();
    let area = Vec4::new(0.0, 0.0, size.0 as f32, size.1 as f32);
    let stages = Vec4::new(
        surfaces.stages[0],
        surfaces.stages[1],
        surfaces.stages[2],
        0.0,
    );
    let overlay_on = if overlay.channel.is_some() { 1.0 } else { 0.0 };
    for _ in 0..site.levels.max(1) {
        let grime = images.add(data_image(size, TextureFormat::Rg8Unorm, &[0, 0]));
        let overlay_image = images.add(data_image(size, TextureFormat::Rg8Unorm, &[0, 0]));
        let rooms = images.add(data_image(size, TextureFormat::Rgba8UnormSrgb, &[0, 0, 0, 0]));
        let floor = materials.add(SurfaceMaterial {
            base: floor_base(),
            extension: SurfaceExtension {
                area,
                stages,
                flags: Vec4::new(1.0, 1.0, overlay_on, 0.0),
                rooms: Vec4::new(crate::rooms::TINT, 0.0, -1.0, 0.0),
                grime: grime.clone(),
                overlay: overlay_image.clone(),
                rooms_texture: rooms.clone(),
            },
        });
        surfaces.levels.push(LevelSurface {
            grime,
            overlay: overlay_image,
            rooms,
            floor,
        });
    }
    let ground_level = &surfaces.levels[0];
    let ground = materials.add(SurfaceMaterial {
        base: StandardMaterial {
            base_color: Color::WHITE,
            perceptual_roughness: 0.95,
            reflectance: 0.2,
            ..default()
        },
        extension: SurfaceExtension {
            area,
            stages,
            flags: Vec4::new(0.0, 1.0, overlay_on, 0.0),
            rooms: Vec4::new(0.0, 0.0, -1.0, 0.0),
            grime: ground_level.grime.clone(),
            overlay: ground_level.overlay.clone(),
            rooms_texture: ground_level.rooms.clone(),
        },
    });
    surfaces.ground = Some(ground);
}

/// Marks ground-layer objects as surfaces that show grime.
pub(crate) fn mark_grime_surfaces(
    add: On<Add<protocol::build::PlacedObject>>,
    mut commands: Commands,
    objects: Query<&protocol::build::PlacedObject>,
) {
    let Ok(object) = objects.get(add.entity) else {
        return;
    };
    if object.layer == protocol::defs::ObjectLayer::Ground {
        commands.entity(add.entity).insert(GrimeSurface {
            level: object.origin.level,
        });
    }
}

/// Gives the meshes of grime surfaces grimy copies of their materials, once
/// their models have spawned.
pub(crate) fn swap_surface_materials(
    mut commands: Commands,
    added: Query<
        (Entity, &MeshMaterial3d<StandardMaterial>),
        Added<MeshMaterial3d<StandardMaterial>>,
    >,
    parents: Query<&ChildOf>,
    grimy: Query<&GrimeSurface>,
    standard: Res<Assets<StandardMaterial>>,
    overlay: Res<TileOverlay>,
    view: Res<ViewLevel>,
    mut surfaces: ResMut<Surfaces>,
    mut materials: ResMut<Assets<SurfaceMaterial>>,
) {
    if !surfaces.ready() || added.is_empty() {
        return;
    }
    for (entity, material) in &added {
        let Some(surface) = parents
            .iter_ancestors(entity)
            .take(8)
            .find_map(|ancestor| grimy.get(ancestor).ok())
        else {
            continue;
        };
        let level = surface.level;
        let Some(textures) = surfaces.levels.get(level as usize) else {
            continue;
        };
        let (grime, overlay_image, rooms_texture) = (
            textures.grime.clone(),
            textures.overlay.clone(),
            textures.rooms.clone(),
        );
        let (w, d) = surfaces.size;
        let stages = surfaces.stages;
        let overlay_on = if overlay.channel.is_some() && view.current == level {
            1.0
        } else {
            0.0
        };
        let handle = surfaces
            .copies
            .entry((material.0.id(), level))
            .or_insert_with(|| {
                materials.add(SurfaceMaterial {
                    base: standard.get(&material.0).cloned().unwrap_or_default(),
                    extension: SurfaceExtension {
                        area: Vec4::new(0.0, 0.0, w as f32, d as f32),
                        stages: Vec4::new(stages[0], stages[1], stages[2], 0.0),
                        flags: Vec4::new(0.0, 1.0, overlay_on, 0.0),
                        rooms: Vec4::new(0.0, 0.0, -1.0, 0.0),
                        grime,
                        overlay: overlay_image,
                        rooms_texture,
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

/// The grime texture's second channel for a tile's crust: full when the
/// tile is encrusted, empty otherwise. Only the threshold is drawn, and
/// replication keeps clients on the right side of it.
pub fn crust_texel(crust: u8) -> u8 {
    if is_encrusted(crust) { 255 } else { 0 }
}

/// Copies tile values of `chunks` into a level texture with one byte per
/// tile per channel, reading each tile with `value`.
pub fn write_chunks(
    image: &mut Image,
    size: (i32, i32),
    channels: usize,
    chunks: impl IntoIterator<Item = ChunkKey>,
    mut value: impl FnMut(TilePos) -> [u8; 2],
) {
    let Some(data) = image.data.as_mut() else {
        return;
    };
    let (w, d) = size;
    for key in chunks {
        let origin = key.origin();
        for dz in 0..protocol::coords::CHUNK_SIZE {
            let z = origin.z + dz;
            if !(0..d).contains(&z) {
                continue;
            }
            for dx in 0..protocol::coords::CHUNK_SIZE {
                let x = origin.x + dx;
                if !(0..w).contains(&x) {
                    continue;
                }
                let tile = TilePos::new(x, z, key.level);
                let values = value(tile);
                let at = (z * w + x) as usize * channels;
                if let Some(slot) = data.get_mut(at..at + channels) {
                    slot.copy_from_slice(&values[..channels]);
                }
            }
        }
    }
}

/// Keeps the overlay strength of every surface material in step with
/// [`TileOverlay`]: on for the selected level's floors (and the ground when
/// that is level 0), off elsewhere.
pub(crate) fn apply_overlay_flag(
    overlay: Res<TileOverlay>,
    view: Res<ViewLevel>,
    surfaces: Res<Surfaces>,
    mut materials: ResMut<Assets<SurfaceMaterial>>,
) {
    if !overlay.is_changed() && !surfaces.is_changed() && !view.is_changed() {
        return;
    }
    let shown = overlay.channel.is_some();
    let handles = surfaces
        .levels
        .iter()
        .enumerate()
        .map(|(level, l)| (l.floor.clone(), level as Level == view.current))
        .chain(surfaces.ground.clone().map(|g| (g, view.current == 0)))
        .chain(
            surfaces
                .copies
                .iter()
                .map(|((_, level), handle)| (handle.clone(), *level == view.current)),
        )
        .collect::<Vec<_>>();
    for (handle, selected) in handles {
        let on = if shown && selected { 1.0 } else { 0.0 };
        if let Some(material) = materials.get(&handle)
            && material.extension.flags.z != on
            && let Some(mut material) = materials.get_mut(&handle)
        {
            material.extension.flags.z = on;
        }
    }
}

/// Chunks whose field textures need refreshing.
#[derive(Default)]
pub(crate) struct FieldTextureState {
    grime: HashSet<ChunkKey>,
    overlay: HashSet<ChunkKey>,
    /// The overlay channel last drawn into the overlay textures.
    overlay_drawn: Option<OverlayChannel>,
    last_upload: f32,
    /// Generation of [`Surfaces`] the textures were filled for.
    filled_for: Option<(i32, i32, usize)>,
}

/// Copies changed field chunks into the level textures, at most a few
/// times a second. Grime always; the overlay only while it is shown.
pub(crate) fn update_field_textures(
    time: Res<Time<Real>>,
    fields: Res<Fields>,
    overlay: Res<TileOverlay>,
    surfaces: Res<Surfaces>,
    mut changed: MessageReader<FieldChunkChanged>,
    mut state: Local<FieldTextureState>,
    mut images: ResMut<Assets<Image>>,
) {
    if !surfaces.ready() {
        changed.clear();
        return;
    }
    let shape = (surfaces.size.0, surfaces.size.1, surfaces.levels.len());
    if state.filled_for != Some(shape) {
        // New textures: everything stored so far.
        state.filled_for = Some(shape);
        state.overlay_drawn = None;
        for kind in [FieldKind::Grime, FieldKind::Litter, FieldKind::Crust] {
            for key in fields.chunk_keys(kind) {
                if kind != FieldKind::Litter {
                    state.grime.insert(key);
                }
                state.overlay.insert(key);
            }
        }
    }
    for change in changed.read() {
        if change.kind != FieldKind::Litter {
            state.grime.insert(change.chunk);
        }
        state.overlay.insert(change.chunk);
    }
    // The overlay channel changed: redraw it whole.
    if overlay.channel != state.overlay_drawn {
        if let Some(channel) = overlay.channel {
            for level in &surfaces.levels {
                if let Some(mut image) = images.get_mut(&level.overlay)
                    && let Some(data) = image.data.as_mut()
                {
                    for texel in data.as_chunks_mut::<2>().0 {
                        texel.copy_from_slice(&[channel.value(&TileFieldValues::default()), 255]);
                    }
                }
            }
            for kind in [FieldKind::Grime, FieldKind::Litter] {
                state.overlay.extend(fields.chunk_keys(kind));
            }
        }
        state.overlay_drawn = overlay.channel;
    }
    let now = time.elapsed_secs();
    if now - state.last_upload < UPLOAD_INTERVAL {
        return;
    }
    if state.grime.is_empty() && (state.overlay.is_empty() || overlay.channel.is_none()) {
        return;
    }
    state.last_upload = now;
    let empty = [0u8; CHUNK_AREA];
    let values = |kind: FieldKind, key: ChunkKey| {
        fields
            .chunk(kind, key)
            .map_or(&empty, |chunk| chunk.values())
    };
    for (level, surface) in surfaces.levels.iter().enumerate() {
        let level = level as Level;
        let grime: Vec<ChunkKey> = state
            .grime
            .iter()
            .copied()
            .filter(|key| key.level == level)
            .collect();
        if !grime.is_empty()
            && let Some(mut image) = images.get_mut(&surface.grime)
        {
            for key in grime {
                let chunk = values(FieldKind::Grime, key);
                let crust = values(FieldKind::Crust, key);
                write_chunks(&mut image, surfaces.size, 2, [key], |tile| {
                    let i = tile.local_index();
                    [chunk[i], crust_texel(crust[i])]
                });
            }
        }
        let Some(channel) = overlay.channel else {
            continue;
        };
        let keys: Vec<ChunkKey> = state
            .overlay
            .iter()
            .copied()
            .filter(|key| key.level == level)
            .collect();
        if !keys.is_empty()
            && let Some(mut image) = images.get_mut(&surface.overlay)
        {
            for key in keys {
                let grime = values(FieldKind::Grime, key);
                let litter = values(FieldKind::Litter, key);
                write_chunks(&mut image, surfaces.size, 2, [key], |tile| {
                    let i = tile.local_index();
                    let value = channel.value(&TileFieldValues {
                        grime: grime[i],
                        litter: litter[i],
                    });
                    [value, 255]
                });
            }
        }
    }
    state.grime.clear();
    if overlay.channel.is_some() {
        state.overlay.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_write_their_tiles_only() {
        let mut image = data_image((40, 40), TextureFormat::R8Unorm, &[0]);
        write_chunks(&mut image, (40, 40), 1, [ChunkKey::new(1, 0, 0)], |tile| {
            [(tile.x - 32) as u8 + 1, 0]
        });
        let data = image.data.as_ref().unwrap();
        assert_eq!(data[0], 0);
        assert_eq!(data[32], 1);
        assert_eq!(data[39], 8);
        assert_eq!(data[40 * 31 + 39], 8);
        assert_eq!(data[40 * 32 + 39], 0, "chunk (1, 0) ends at z = 31");
    }

    #[test]
    fn only_encrusted_tiles_show_crust() {
        use protocol::grime::ENCRUSTED;
        assert_eq!(crust_texel(0), 0);
        assert_eq!(crust_texel(ENCRUSTED - 1), 0);
        assert_eq!(crust_texel(ENCRUSTED), 255);
        assert_eq!(crust_texel(255), 255);
    }

    #[test]
    fn cleanliness_adds_litter_to_grime() {
        let channel = OverlayChannel::Cleanliness;
        assert_eq!(channel.value(&TileFieldValues::default()), 0);
        assert_eq!(
            channel.value(&TileFieldValues {
                grime: 100,
                litter: 1
            }),
            170
        );
        assert_eq!(
            channel.value(&TileFieldValues {
                grime: 250,
                litter: 200
            }),
            255
        );
    }

    /// What refreshing a whole 512 by 512 level costs on the CPU: every
    /// chunk copied into the texture. A normal update copies a handful.
    #[test]
    fn a_whole_large_level_copies_quickly() {
        let size = (512, 512);
        let mut image = data_image(size, TextureFormat::R8Unorm, &[0]);
        let chunks: Vec<ChunkKey> = (0..16)
            .flat_map(|cz| (0..16).map(move |cx| ChunkKey::new(cx, cz, 0)))
            .collect();
        let values = [77u8; CHUNK_AREA];
        let started = std::time::Instant::now();
        write_chunks(&mut image, size, 1, chunks, |tile| {
            [values[tile.local_index()], 0]
        });
        let elapsed = started.elapsed().as_secs_f32() * 1000.0;
        println!(
            "{} chunks into a {} KB texture in {elapsed:.2} ms",
            16 * 16,
            image.data.as_ref().unwrap().len() / 1024
        );
        assert!(image.data.as_ref().unwrap().iter().all(|&v| v == 77));
    }
}
