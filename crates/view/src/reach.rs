//! Objects customers cannot get to, worked out on the client and marked
//! "can't be reached".
//!
//! Nothing published says which objects are unreachable, but everything the
//! server's walkability map is built from is replicated: the grid's floors
//! and walls, the placed objects (in [`build::ObjectIndex`]), the site and
//! the game data. So the client keeps its own [`NavGrid`] from the same
//! sources, updated incrementally as the server's is, and asks the same
//! question the server's walkers do: is the tile where a customer stands to
//! use the object joined to the outdoors (the site's edge or a landing pad),
//! where customers arrive? The one input the client lacks is a docked
//! ship's hull, which blocks its pad for a while; it never walls anything
//! in for good, so it is left out.
//!
//! The stand spot is the object's `use` socket or the tile in front of it,
//! as the server's walkers choose it.

use std::collections::HashSet;

use bevy::prelude::*;
use build::ObjectIndex;
use content::ModelMetas;
use grid::{ChunkChanged, Grid};
use nav::{NavChanges, NavGrid, NavSources};
use protocol::build::{PlacedObject, footprint_rect};
use protocol::coords::TilePos;
use protocol::defs::{GameData, ObjectDef};
use protocol::economy::{GoodKind, Stock};
use protocol::site::Site;

use crate::labels::{WorldAnchor, font};
use crate::picking::Pickable3d;

/// How far from its stand spot a walker looks for a walkable tile, as the
/// server's walkers do.
pub const STAND_RADIUS: u32 = 3;
/// The map is brought up to date at most this often, in seconds.
const UPDATE_INTERVAL: f32 = 0.5;

/// Objects customers use that no customer can reach, by entity. Read by
/// the inspector and the guide's pointer.
#[derive(Resource, Default, Debug)]
pub struct Unreachable(pub HashSet<Entity>);

impl Unreachable {
    pub fn contains(&self, entity: Entity) -> bool {
        self.0.contains(&entity)
    }
}

/// The client's own walkability map and the changes waiting for it.
#[derive(Resource, Default)]
pub struct ClientNav {
    pub map: NavGrid,
    pending: NavChanges,
    /// Objects added or removed since the verdicts were last worked out.
    objects_changed: bool,
    last_update: f32,
}

/// Whether customers walk up to an object of this kind to use it: things
/// that sell to them (fuel tanks excepted), and toilets, sinks, tables and
/// seats.
pub fn customers_use(def: &ObjectDef, data: &GameData) -> bool {
    let sells = def.stocks.iter().any(|stock| {
        data.good(&stock.good)
            .is_some_and(|good| good.kind != GoodKind::Fuel)
    });
    sells
        || ["cabinet", "counter", "shelf", "toilet", "sink", "table"]
            .iter()
            .any(|tag| def.has_tag(tag))
}

/// Where a customer stands to use an object: its `use` socket, or the
/// middle of the tile in front of it. The same spot the server's walkers
/// head for.
pub fn stand_spot(object: &PlacedObject, metas: &ModelMetas) -> Vec3 {
    if let Some(pose) = metas.object_socket(object, "use") {
        return pose.pos;
    }
    let facing = object.rotation.facing();
    let reach = if object.rotation.is_sideways() {
        object.size.w as f32
    } else {
        object.size.d as f32
    } * 0.5
        + 0.5;
    object.center() + Vec3::new(facing.x as f32, 0.0, facing.y as f32) * reach
}

/// Whether customers can reach `object` on `map`: the walkable tile nearest
/// its stand spot is joined to the outdoors.
pub fn reachable(map: &NavGrid, object: &PlacedObject, metas: &ModelMetas) -> bool {
    let spot = stand_spot(object, metas);
    let tile = TilePos::from_world(spot, object.origin.level);
    map.nearest_walkable(tile, STAND_RADIUS)
        .is_some_and(|stand| map.reaches_outdoors(stand))
}

pub(crate) fn queue_inserted_object(
    insert: On<Insert<PlacedObject>>,
    objects: Query<&PlacedObject>,
    nav: Option<ResMut<ClientNav>>,
) {
    if let (Ok(object), Some(mut nav)) = (objects.get(insert.entity), nav) {
        nav.pending.tiles(footprint_rect(object.origin, object.size));
        nav.objects_changed = true;
    }
}

pub(crate) fn queue_discarded_object(
    discard: On<Discard<PlacedObject>>,
    objects: Query<&PlacedObject>,
    nav: Option<ResMut<ClientNav>>,
) {
    if let (Ok(object), Some(mut nav)) = (objects.get(discard.entity), nav) {
        nav.pending.tiles(footprint_rect(object.origin, object.size));
        nav.objects_changed = true;
    }
}

/// Keeps the client's map current and works out which objects customers
/// cannot reach.
pub(crate) fn update_reachability(
    time: Res<Time<crate::clock::AnimationTime>>,
    site: Option<Res<Site>>,
    grid: Res<Grid>,
    index: Res<ObjectIndex>,
    data: Res<GameData>,
    metas: Res<ModelMetas>,
    mut changed: MessageReader<ChunkChanged>,
    objects: Query<(Entity, &PlacedObject)>,
    mut nav: ResMut<ClientNav>,
    mut unreachable: ResMut<Unreachable>,
) {
    for ChunkChanged(key) in changed.read() {
        nav.pending.chunk(*key);
    }
    let Some(site) = site else { return };
    let now = time.elapsed_secs();
    let ready = nav.map.matches_site(&site);
    if ready && nav.pending.is_empty() && !nav.objects_changed {
        return;
    }
    if ready && now - nav.last_update < UPDATE_INTERVAL {
        return;
    }
    nav.last_update = now;
    let src = NavSources {
        site: &site,
        grid: &grid,
        objects: &index,
        data: &data,
    };
    let nav = &mut *nav;
    if ready {
        let changes = std::mem::take(&mut nav.pending);
        if !changes.is_empty() {
            nav.map.update(&src, &changes);
        }
    } else {
        nav.map.rebuild(&src);
        nav.pending.clear();
    }
    nav.objects_changed = false;
    let mut found = HashSet::new();
    for (entity, object) in &objects {
        let Some(def) = data.object(&object.def) else {
            continue;
        };
        if customers_use(def, &data) && !reachable(&nav.map, object, &metas) {
            found.insert(entity);
        }
    }
    if unreachable.0 != found {
        unreachable.0 = found;
    }
}

/// The "can't be reached" marks, by object.
#[derive(Resource, Default)]
pub(crate) struct ReachMarkers(std::collections::HashMap<Entity, Entity>);

/// Marks every unreachable object.
pub(crate) fn update_reach_markers(
    mut commands: Commands,
    unreachable: Res<Unreachable>,
    stocks: Query<&Stock>,
    pickables: Query<&Pickable3d>,
    mut markers: ResMut<ReachMarkers>,
) {
    if !unreachable.is_changed() {
        return;
    }
    markers.0.retain(|object, marker| {
        if unreachable.contains(*object) {
            return true;
        }
        commands.entity(*marker).despawn();
        false
    });
    for &object in &unreachable.0 {
        if markers.0.contains_key(&object) {
            continue;
        }
        let top = pickables.get(object).map_or(1.5, |p| p.max.y);
        // Above a sold-out marker, if there is one, and above the walls
        // that usually shut it in, so they do not hide the mark.
        let height = (top + if stocks.contains(object) { 0.95 } else { 0.4 })
            .max(protocol::coords::WALL_HEIGHT + 0.25);
        let text = commands
            .spawn((
                Text::new("\u{1F6A7} CAN'T BE REACHED"),
                font(14.0, 800),
                TextColor(Color::WHITE),
                Pickable::IGNORE,
            ))
            .id();
        let marker = commands
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    padding: UiRect::axes(px(8), px(3)),
                    border: UiRect::all(px(2)),
                    border_radius: BorderRadius::all(px(6)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.42, 0.18, 0.62, 0.95)),
                BorderColor::all(Color::srgb(0.92, 0.85, 1.0)),
                WorldAnchor {
                    target: object,
                    height,
                },
                GlobalZIndex(-11),
                Visibility::Hidden,
                Pickable::IGNORE,
            ))
            .add_child(text)
            .id();
        markers.0.insert(object, marker);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::build::WallId;
    use protocol::coords::{Rotation, TilePos};
    use protocol::defs::{Footprint, ObjectLayer};

    /// A cabinet facing south at (20, 20), shut in by walls round the tile
    /// in front of it and its own tile, is out of reach until a wall goes.
    #[test]
    fn a_walled_in_cabinet_cannot_be_reached_until_a_wall_goes() {
        let root = content::find_assets_root().expect("assets folder");
        let data = content::load_game_data(&root).expect("data");
        let site = Site::from_map(&data.maps[0]);
        let metas = ModelMetas::default();
        let cabinet = PlacedObject {
            def: "drink_cabinet".into(),
            origin: TilePos::new(20, 20, 0),
            rotation: Rotation::default(),
            size: Footprint::new(1, 1),
            layer: ObjectLayer::Standard,
            owner: None,
        };
        let mut index = ObjectIndex::default();
        index.insert(Entity::from_raw_u32(7).unwrap(), cabinet.clone());
        let mut grid = Grid::default();
        let map = |grid: &Grid, index: &ObjectIndex| {
            NavGrid::build(&NavSources {
                site: &site,
                grid,
                objects: index,
                data: &data,
            })
        };
        assert!(reachable(&map(&grid, &index), &cabinet, &metas));
        // A box of walls round the cabinet and the tiles about it.
        for x in 18..23 {
            grid.set_wall(TilePos::new(x, 18, 0).north_edge(), WallId(1));
            grid.set_wall(TilePos::new(x, 22, 0).south_edge(), WallId(1));
        }
        for z in 18..23 {
            grid.set_wall(TilePos::new(18, z, 0).west_edge(), WallId(1));
            grid.set_wall(TilePos::new(22, z, 0).east_edge(), WallId(1));
        }
        assert!(!reachable(&map(&grid, &index), &cabinet, &metas));
        // One wall down and the way is open.
        grid.set_wall(TilePos::new(20, 22, 0).south_edge(), WallId::NONE);
        assert!(reachable(&map(&grid, &index), &cabinet, &metas));
        let def = data.object("drink_cabinet").unwrap();
        assert!(customers_use(def, &data));
        assert!(!customers_use(data.object("fuel_tank").unwrap(), &data));
    }
}
