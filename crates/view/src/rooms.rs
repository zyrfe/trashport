//! Rooms on the floor: a soft tint in each room type's colour, an outline
//! where rooms meet anything else, and a name label over each room.
//!
//! The tint is one shader approach per level, like grime: each level has a
//! texture with one texel per tile (`Rgba8UnormSrgb`, the size of the site)
//! holding the room type's colour and, in alpha, a small tag for the room,
//! so the floor shader can outline rooms where the tag changes. It is filled
//! from the mirrored [`RoomMap`] when a chunk of it changes, and from a
//! room's bounds when its type changes. The selected room and the room tool
//! make the tint stronger through the floor materials' uniforms
//! ([`RoomHighlight`]), so selection never rewrites the texture.
//!
//! Each room's replicated entity gets a transform at the middle of its
//! bounds and a [`LevelMember`], and a label anchored over it with the
//! usual occlusion and level rules. A room that is not working shows a
//! warning sign on its label.

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;
use camera::LevelMember;
use protocol::coords::{CHUNK_SIZE, ChunkKey, Level, TilePos, level_floor_y};
use protocol::defs::GameData;
use protocol::rooms::{Room, RoomId, RoomShape, RoomStatus};
use ::rooms::{RoomChunkChanged, RoomIndex, RoomMap};

use crate::labels::{WorldAnchor, font};
use crate::surface::Surfaces;

/// How strongly every room tints its floor.
pub const TINT: f32 = 0.2;
/// How much stronger while the room tool is out.
pub const TOOL_BOOST: f32 = 0.18;
/// How high over a room's floor its label floats, in metres.
pub const LABEL_HEIGHT: f32 = 2.3;

/// Which room is selected and whether the room tool is out. Set by the
/// build tools every frame.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RoomHighlight {
    pub tool: bool,
    pub selected: Option<RoomId>,
}

/// The tag a room's tiles carry in the room texture: never 0, which means
/// no room. Rooms 127 ids apart share a tag, which only matters if they
/// touch.
pub fn room_tag(id: RoomId) -> u8 {
    if id.is_none() {
        0
    } else {
        1 + (id.0 % 127) as u8
    }
}

/// Chunks of the room textures waiting to be refreshed.
#[derive(Default)]
pub(crate) struct RoomTextureState {
    dirty: HashSet<ChunkKey>,
    filled_for: Option<(i32, i32, usize)>,
}

/// Copies room colours and tags into each level's room texture.
pub(crate) fn update_room_textures(
    surfaces: Res<Surfaces>,
    map: Res<RoomMap>,
    data: Res<GameData>,
    index: Res<RoomIndex>,
    rooms: Query<&Room>,
    changed: Query<&RoomShape, Or<(Changed<Room>, Changed<RoomShape>)>>,
    mut chunk_changes: MessageReader<RoomChunkChanged>,
    mut state: Local<RoomTextureState>,
    mut images: ResMut<Assets<Image>>,
) {
    if !surfaces.ready() {
        return;
    }
    let shape = (surfaces.size.0, surfaces.size.1, surfaces.levels.len());
    if state.filled_for != Some(shape) {
        state.filled_for = Some(shape);
        let keys: Vec<ChunkKey> = map.chunks().map(|(key, _)| key).collect();
        state.dirty.extend(keys);
    }
    for RoomChunkChanged(key) in chunk_changes.read() {
        state.dirty.insert(*key);
    }
    // A room whose type or extent changed, or that arrived after its tiles.
    for shape in &changed {
        let bounds = shape.bounds;
        let min = TilePos::new(bounds.min_x, bounds.min_z, bounds.level).chunk();
        let max = TilePos::new(bounds.max_x, bounds.max_z, bounds.level).chunk();
        for cz in min.cz..=max.cz {
            for cx in min.cx..=max.cx {
                state.dirty.insert(ChunkKey::new(cx, cz, bounds.level));
            }
        }
    }
    if state.dirty.is_empty() {
        return;
    }
    let colors: HashMap<RoomId, [u8; 3]> = index
        .iter()
        .filter_map(|(id, entity)| {
            let room = rooms.get(entity).ok()?;
            let color = data
                .room_type(&room.kind)
                .map_or([200, 200, 200], |def| def.color_array());
            Some((id, color))
        })
        .collect();
    let (w, d) = surfaces.size;
    for key in std::mem::take(&mut state.dirty) {
        let Some(level) = surfaces.levels.get(key.level as usize) else {
            continue;
        };
        let Some(mut image) = images.get_mut(&level.rooms) else {
            continue;
        };
        let Some(pixels) = image.data.as_mut() else {
            continue;
        };
        let chunk = map.chunk(key);
        let origin = key.origin();
        for dz in 0..CHUNK_SIZE {
            let z = origin.z + dz;
            if !(0..d).contains(&z) {
                continue;
            }
            for dx in 0..CHUNK_SIZE {
                let x = origin.x + dx;
                if !(0..w).contains(&x) {
                    continue;
                }
                let tile = TilePos::new(x, z, key.level);
                let id = chunk.map_or(RoomId::NONE, |c| c.tiles()[tile.local_index()]);
                let texel = if id.is_none() {
                    [0, 0, 0, 0]
                } else {
                    let [r, g, b] = colors.get(&id).copied().unwrap_or([200, 200, 200]);
                    [r, g, b, room_tag(id)]
                };
                let at = (z * w + x) as usize * 4;
                if let Some(slot) = pixels.get_mut(at..at + 4) {
                    slot.copy_from_slice(&texel);
                }
            }
        }
    }
}

/// Keeps the floor materials' room uniforms in step with [`RoomHighlight`].
pub(crate) fn apply_room_highlight(
    highlight: Res<RoomHighlight>,
    surfaces: Res<Surfaces>,
    mut materials: ResMut<Assets<crate::surface::SurfaceMaterial>>,
) {
    if !highlight.is_changed() && !surfaces.is_changed() {
        return;
    }
    let wanted = Vec4::new(
        TINT,
        if highlight.tool { TOOL_BOOST } else { 0.0 },
        highlight.selected.map_or(-1.0, |id| room_tag(id) as f32),
        0.0,
    );
    for level in &surfaces.levels {
        if materials
            .get(&level.floor)
            .is_some_and(|m| m.extension.rooms != wanted)
            && let Some(mut material) = materials.get_mut(&level.floor)
        {
            material.extension.rooms = wanted;
        }
    }
}

/// The label over one room.
#[derive(Component)]
pub(crate) struct RoomLabel {
    name: Entity,
    warning: Entity,
    kind: Entity,
    rim: Entity,
}

/// Which label belongs to which room entity.
#[derive(Resource, Default)]
pub(crate) struct RoomLabels(HashMap<Entity, Entity>);

/// Where a room's label and transform sit: over the middle of its bounds.
pub fn room_anchor(shape: &RoomShape, level: Level) -> Vec3 {
    let b = shape.bounds;
    Vec3::new(
        (b.min_x + b.max_x + 1) as f32 * 0.5,
        level_floor_y(level),
        (b.min_z + b.max_z + 1) as f32 * 0.5,
    )
}

/// Gives each room a place in the world and a label, keeps them in step,
/// and removes the labels of rooms that went.
pub(crate) fn update_room_labels(
    mut commands: Commands,
    data: Res<GameData>,
    highlight: Res<RoomHighlight>,
    rooms: Query<(
        Entity,
        Ref<Room>,
        Ref<RoomShape>,
        Option<Ref<RoomStatus>>,
        Has<Transform>,
    )>,
    mut labels: ResMut<RoomLabels>,
    states: Query<&RoomLabel>,
    mut texts: Query<&mut Text>,
    mut nodes: Query<&mut Node>,
    mut backgrounds: Query<&mut BackgroundColor>,
    mut borders: Query<&mut BorderColor>,
) {
    labels.0.retain(|room, label| {
        if rooms.contains(*room) {
            return true;
        }
        commands.entity(*label).despawn();
        false
    });
    for (entity, room, shape, status, placed) in &rooms {
        let at = room_anchor(&shape, room.level);
        if !placed {
            commands.entity(entity).insert((
                Transform::from_translation(at),
                Visibility::default(),
                LevelMember(room.level),
            ));
        } else if shape.is_changed() || room.is_changed() {
            commands
                .entity(entity)
                .insert((Transform::from_translation(at), LevelMember(room.level)));
        }
        let def = data.room_type(&room.kind);
        let color = def.map_or(Color::srgb(0.6, 0.6, 0.6), |d| {
            Color::srgb_u8(d.color.0, d.color.1, d.color.2)
        });
        let working = status.as_ref().is_none_or(|s| s.working);
        let label = match labels.0.get(&entity) {
            Some(label) => *label,
            None => {
                let label = spawn_label(&mut commands, entity);
                labels.0.insert(entity, label);
                continue;
            }
        };
        let Ok(parts) = states.get(label) else {
            continue;
        };
        if let Ok(mut text) = texts.get_mut(parts.name)
            && text.0 != room.name
        {
            text.0 = room.name.clone();
        }
        let kind = def.map_or(room.kind.clone(), |d| d.name.clone());
        if let Ok(mut text) = texts.get_mut(parts.kind)
            && text.0 != kind
        {
            text.0 = kind;
        }
        let show = |node: &mut Node, shown: bool| {
            let display = if shown { Display::Flex } else { Display::None };
            if node.display != display {
                node.display = display;
            }
        };
        if let Ok(mut node) = nodes.get_mut(parts.warning) {
            show(&mut node, !working);
        }
        if let Ok(mut node) = nodes.get_mut(parts.kind) {
            show(&mut node, highlight.tool || highlight.selected == Some(room.id));
        }
        let dark = Color::from(color.to_linear() * 0.32).with_alpha(0.9);
        if let Ok(mut background) = backgrounds.get_mut(parts.rim) {
            background.set_if_neq(BackgroundColor(dark));
        }
        let rim = if highlight.selected == Some(room.id) {
            Color::WHITE
        } else if working {
            color
        } else {
            Color::srgb(1.0, 0.72, 0.3)
        };
        if let Ok(mut border) = borders.get_mut(parts.rim) {
            border.set_all(rim);
        }
    }
}

fn spawn_label(commands: &mut Commands, room: Entity) -> Entity {
    let warning = commands
        .spawn((
            Text::new("\u{26A0}"),
            font(14.0, 800),
            TextColor(Color::srgb(1.0, 0.78, 0.3)),
            Node {
                display: Display::None,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    let name = commands
        .spawn((
            Text::new(""),
            font(13.5, 700),
            TextColor(Color::WHITE),
            Pickable::IGNORE,
        ))
        .id();
    let line = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: px(5),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .add_children(&[warning, name])
        .id();
    let kind = commands
        .spawn((
            Text::new(""),
            font(11.5, 600),
            TextColor(Color::srgba(1.0, 1.0, 1.0, 0.75)),
            Node {
                display: Display::None,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    let rim = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                padding: UiRect::axes(px(7), px(1)),
                border: UiRect::all(px(1.5)),
                border_radius: BorderRadius::all(px(8)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.1, 0.1, 0.1, 0.8)),
            BorderColor::all(Color::WHITE),
            Pickable::IGNORE,
        ))
        .add_children(&[line, kind])
        .id();
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            WorldAnchor {
                target: room,
                height: LABEL_HEIGHT,
            },
            GlobalZIndex(-14),
            Visibility::Hidden,
            Pickable::IGNORE,
            RoomLabel {
                name,
                warning,
                kind,
                rim,
            },
        ))
        .add_child(rim)
        .id()
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::coords::TileRect;

    #[test]
    fn tags_are_never_zero() {
        assert_eq!(room_tag(RoomId::NONE), 0);
        assert_eq!(room_tag(RoomId(1)), 2);
        assert!((1..2000).all(|id| room_tag(RoomId(id)) != 0));
    }

    #[test]
    fn anchors_sit_mid_room() {
        let shape = RoomShape {
            tiles: 12,
            bounds: TileRect::from_corners(TilePos::new(10, 4, 1), TilePos::new(13, 6, 1)),
        };
        let at = room_anchor(&shape, 1);
        assert_eq!(at, Vec3::new(12.0, level_floor_y(1), 5.5));
    }
}

/// Each entrance has its own sign, including when the player moves a door.
pub(crate) fn restroom_signs(
    mut commands: Commands,
    rooms: Query<(Entity, &Room, &protocol::rooms::RoomEntrances, &protocol::rooms::RoomStats,
                  Has<protocol::rooms::RestroomOccupied>)>,
    mut signs: Local<HashMap<(Entity, usize), Entity>>,
    mut widgets: Query<(&mut Text, &mut BackgroundColor, &mut crate::labels::AnchorPoint)>,
) {
    signs.retain(|&(entity, index), sign| {
        let exists = rooms.get(entity).is_ok_and(|(_, room, entrances, _, _)| {
            room.kind == "restroom" && index < entrances.0.len()
        });
        if !exists { commands.entity(*sign).despawn(); }
        exists
    });
    for (entity, room, entrances, stats, occupied) in &rooms {
        if room.kind != "restroom" { continue; }
        let mut caption = String::from(if occupied { "Occupied" } else { "Empty" });
        let tentacles = stats.count("tentacle_washer");
        let scrubbers = stats.count("head_scrubber");
        for (present, glyph) in [
            (stats.count("toilet") > 0, "🚽"),
            (stats.count("sink") > tentacles.saturating_add(scrubbers), "🚰"),
            (tentacles > 0, "🐙"),
            (scrubbers > 0, "🧽"),
        ] {
            if present { caption.push(' '); caption.push_str(glyph); }
        }
        let color = if occupied { Color::srgb(0.48, 0.16, 0.10) } else { Color::srgb(0.10, 0.34, 0.22) };
        for (i, entrance) in entrances.0.iter().enumerate() {
            let at = entrance.center();
            let sign = signs.entry((entity, i)).or_insert_with(|| commands.spawn((
                Text::new(caption.clone()), font(13.5, 700), TextColor(Color::WHITE),
                BackgroundColor(color),
                Node { position_type: PositionType::Absolute, padding: UiRect::axes(px(6), px(2)),
                       border_radius: BorderRadius::all(px(5)), ..default() },
                WorldAnchor { target: entity, height: protocol::coords::WALL_HEIGHT + 0.18 },
                crate::labels::AnchorPoint(at), GlobalZIndex(-13), Pickable::IGNORE,
            )).id());
            if let Ok((mut text, mut background, mut point)) = widgets.get_mut(*sign) {
                if text.0 != caption { text.0.clone_from(&caption); }
                background.set_if_neq(BackgroundColor(color));
                if point.0 != at { point.0 = at; }
            }
        }
    }
}
