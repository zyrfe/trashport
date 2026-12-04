//! Whether a room works: its checklist, entrances and statistics, worked out
//! from its tiles, the walls and the objects in it.
//!
//! Only rooms marked dirty are worked out, once per frame, in
//! [`crate::RoomsSystems::Status`]. A room is marked when its tiles, type or
//! inputs change, when an object is placed or removed on or next to it or
//! breaks or is fixed, when a wall on one of its edges changes, when floor
//! beside it changes, or when what the rest of the port can reach changes
//! so that it can or cannot be reached any more (see [`crate::follow`]).
//!
//! # Rules
//!
//! - **Ways in.** Across each boundary edge: a solid wall is closed; a
//!   doorway is a one-tile entrance if both its tiles can be stood on; an
//!   unwalled edge is part of a gap entrance if both can, and otherwise a
//!   hole an enclosed room must wall up. The foot or top of stairs whose
//!   entry or landing is in the room is an entrance too, as are stairs
//!   standing in the room.
//! - **Enclosed types** need a wall or a doorway on every boundary edge,
//!   except gaps used as entrances no wider than `max_entrance_width`, and
//!   at least one entrance. A doorway is always one tile.
//! - **Reachable.** An entrance counts towards working only if walkers who
//!   arrive at the port (on the ground at the site's edge, or on a landing
//!   pad) can get to it: [`nav::NavGrid::reaches_outdoors`] at its inside
//!   tile. A room with entrances but none reachable reads "Cannot be
//!   reached", distinct from "Has no way in".
//! - **Stairs** may stand in a room. Their tiles stay in it but are not
//!   floor to use: they do not count towards its size or its widest space.
//!   The stairwell above has no floor, so it is in no room; the landing may
//!   be, and the top of the stairs is then a way in.
//! - **Broken objects.** A required object that is out of order counts as
//!   missing for working, with its own line ("The grill is out of order").
//!   Broken objects add no quality and no capacity.
//! - **Kitchens.** A room whose type is a kitchen for another
//!   (`kitchen_for`) cooks for every room of that type it shares an edge
//!   with that has no solid wall on it: open floor or a doorway, a pass to
//!   hand meals through. The room cooked for keeps the lowest-numbered such
//!   kitchen, a working one first. While that kitchen works, its required
//!   objects marked `from_kitchen` (the cooker) and its staff count as met.
//!   While it does not, and the room is short of those objects itself, it
//!   reads "The kitchen next door is not working" instead, and leaves the
//!   staff to the kitchen's own checklist. A kitchen is worked out before
//!   the rooms it cooks for, and they are marked whenever it starts or stops
//!   working or the rooms next to it change.
//! - **Staff.** A type with `staff` needs its `count` of that role, or one
//!   for each `operated` object in the room if that is more: a tinker shed
//!   with two benches needs two researchers. Broken objects still count, so
//!   a breakdown does not send staff away.

use std::collections::{BTreeMap, BTreeSet};

use bevy::prelude::*;
use build::ObjectIndex;
use content::ModelMetas;
use grid::Grid;
use nav::NavGrid;
use protocol::build::{PlacedObject, StairsLayout};
use protocol::coords::{Edge, EdgeAxis, TilePos, TileRect, Vertex, WallRun};
use protocol::defs::{GameData, ObjectKind, ObjectLayer};
use protocol::rooms::{
    Enclosure, Entrance, EntranceKind, NeedCapacity, Room, RoomChange, RoomChanged,
    RoomEntrances, RoomId, RoomNeed, RoomProblem, RoomQuality, RoomShape, RoomStats, RoomStatus,
    Side, TagCount,
};
use protocol::site::Site;
use protocol::wear::OutOfOrder;

use crate::map::RoomMap;
use crate::registry::{RoomRecord, Rooms};

/// What working a room out knows of the others: for a kitchen's customers,
/// whether the kitchen next door is working.
pub trait OtherRooms {
    /// The type and whether it is working of room `id`, if it exists.
    fn kind_and_working(&self, id: RoomId) -> Option<(&str, bool)>;
}

impl OtherRooms for Rooms {
    fn kind_and_working(&self, id: RoomId) -> Option<(&str, bool)> {
        self.get(id).map(|record| (record.kind(), record.is_working()))
    }
}

/// No other rooms: a room worked out alone.
pub struct NoOtherRooms;

impl OtherRooms for NoOtherRooms {
    fn kind_and_working(&self, _: RoomId) -> Option<(&str, bool)> {
        None
    }
}

/// Quality every room starts from.
pub const QUALITY_BASE: i16 = 40;
/// Most quality the optional objects can add together.
pub const FURNISHING_MAX: i16 = 50;
/// Most quality floor beyond the minimum can add; reached at twice the
/// type's minimum tiles.
pub const SPACE_MAX: i16 = 10;

const LAYERS: [ObjectLayer; 2] = [ObjectLayer::Standard, ObjectLayer::Ground];

/// Everything a status recompute reads.
pub struct EvalContext<'a> {
    pub grid: &'a Grid,
    pub site: Option<&'a Site>,
    pub data: &'a GameData,
    pub objects: &'a ObjectIndex,
    pub map: &'a RoomMap,
    pub metas: Option<&'a ModelMetas>,
    /// The walkability map, for whether entrances can be reached. Without
    /// one, or before it is built, every entrance counts as reachable.
    pub nav: Option<&'a NavGrid>,
}

/// The result of working a room out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Evaluation {
    pub objects: Vec<Entity>,
    pub by_tag: BTreeMap<String, Vec<Entity>>,
    pub entrances: Vec<Entrance>,
    pub status: RoomStatus,
    pub stats: RoomStats,
    pub serves: Vec<RoomNeed>,
    /// Whether some entrance can be reached from outdoors, as far as the
    /// map said; true without a map.
    pub reachable: bool,
    /// For a room kitchens cook for: the kitchen next door that does.
    pub kitchen: Option<RoomId>,
    /// For a kitchen: the rooms next door it cooks for, by their type.
    pub cooks_for: BTreeSet<RoomId>,
}

impl EvalContext<'_> {
    /// Whether a movement-blocking object stands on `tile`.
    pub fn blocked(&self, tile: TilePos) -> bool {
        LAYERS.into_iter().any(|layer| {
            self.objects
                .at(tile, layer)
                .and_then(|entity| self.objects.get(entity))
                .and_then(|object| self.data.object(&object.def))
                .is_some_and(|def| def.blocks_movement)
        })
    }

    /// Whether a walker can stand on `tile`: inside the site, on ground or
    /// floor, and not on a blocking object.
    pub fn standable(&self, tile: TilePos) -> bool {
        self.site.is_none_or(|site| site.contains(tile))
            && (tile.level == 0 || self.grid.has_floor(tile))
            && !self.blocked(tile)
    }

    /// The stairs standing on `tile`, if any.
    pub fn stairs_on(&self, tile: TilePos) -> Option<StairsLayout> {
        let object = self.objects.get(self.objects.at(tile, ObjectLayer::Standard)?)?;
        self.is_stairs(object).then(|| StairsLayout::of(object))
    }

    fn is_stairs(&self, object: &PlacedObject) -> bool {
        self.data
            .object(&object.def)
            .is_some_and(|def| def.kind == ObjectKind::Stairs)
    }

    /// Whether walkers who arrive at the port can get to `tile`. True with
    /// no map to ask.
    pub fn reaches_outdoors(&self, tile: TilePos) -> bool {
        self.nav
            .filter(|nav| nav.is_ready())
            .is_none_or(|nav| nav.reaches_outdoors(tile))
    }

    /// Places an object of `def` offers for `tag`: one per `<tag>_N` (or
    /// `<tag>`) socket of its model, or one if it has none.
    fn places(&self, def: &str, tag: &str) -> u16 {
        let sockets = self.metas.and_then(|metas| metas.get(def)).map_or(0, |meta| {
            meta.sockets
                .keys()
                .filter(|name| {
                    name.as_str() == tag
                        || name
                            .strip_prefix(tag)
                            .is_some_and(|rest| rest.starts_with('_'))
                })
                .count()
        });
        sockets.max(1) as u16
    }
}

/// Works a room out from the world, alone: as [`evaluate_with`], with no
/// kitchen next door. `broken` says which objects are out of order.
pub fn evaluate(
    ctx: &EvalContext,
    record: &RoomRecord,
    broken: impl Fn(Entity) -> bool,
) -> Evaluation {
    evaluate_with(ctx, record, broken, &NoOtherRooms)
}

/// The rooms on `record`'s level that share an edge with it with no solid
/// wall on it, in id order.
pub fn open_neighbours(ctx: &EvalContext, record: &RoomRecord) -> BTreeSet<RoomId> {
    let id = record.id();
    let mut found = BTreeSet::new();
    for tile in record.tiles() {
        for side in Side::ALL {
            let across = side.neighbour(tile);
            let Some(other) = ctx.map.at(across) else {
                continue;
            };
            if other != id && !found.contains(&other) && !ctx.has_solid_wall(side.edge_of(tile)) {
                found.insert(other);
            }
        }
    }
    found
}

/// Works a room out from the world. `broken` says which objects are out of
/// order; `others` what is known of the other rooms, for a kitchen next
/// door.
pub fn evaluate_with(
    ctx: &EvalContext,
    record: &RoomRecord,
    broken: impl Fn(Entity) -> bool,
    others: &dyn OtherRooms,
) -> Evaluation {
    let id = record.id();
    let inside = |tile: TilePos| ctx.map.is_in(tile, id);
    let area = record.tile_count() as u32;

    // Objects whose whole footprint is in the room count for it.
    let mut seen = BTreeSet::new();
    for tile in record.tiles() {
        for layer in LAYERS {
            if let Some(entity) = ctx.objects.at(tile, layer) {
                seen.insert(entity);
            }
        }
    }
    let mut objects = Vec::new();
    let mut straddling = 0u16;
    // Stairs with a tile in the room: their tiles are not floor to use.
    let mut flights: Vec<StairsLayout> = Vec::new();
    // In the order they stand (`build::ObjectKey`), not by entity: what
    // comes first in a room's lists (the counter a customer heads for, the
    // shelf they buy from) must not depend on entity ids.
    let mut seen: Vec<Entity> = seen.into_iter().collect();
    seen.sort_by_key(|&entity| (ctx.objects.key(entity), entity));
    for entity in seen {
        let Some(object) = ctx.objects.get(entity) else {
            continue;
        };
        if ctx.is_stairs(object) {
            flights.push(StairsLayout::of(object));
        }
        if object.tiles().all(inside) {
            objects.push(entity);
        } else {
            straddling += 1;
        }
    }
    let stair_tiles: BTreeSet<TilePos> = flights
        .iter()
        .flat_map(|flight| flight.tiles())
        .filter(|&tile| inside(tile))
        .collect();
    let usable = |tile: TilePos| inside(tile) && !stair_tiles.contains(&tile);
    let usable_area = area - stair_tiles.len() as u32;
    let widest = widest_square(record.bounds(), usable);

    let mut by_tag: BTreeMap<String, Vec<Entity>> = BTreeMap::new();
    let mut places: BTreeMap<&str, u16> = BTreeMap::new();
    // The same for objects in working order.
    let mut working_places: BTreeMap<&str, u16> = BTreeMap::new();
    for &entity in &objects {
        let Some(def) = ctx
            .objects
            .get(entity)
            .and_then(|object| ctx.data.object(&object.def))
        else {
            continue;
        };
        let works = !broken(entity);
        for tag in &def.tags {
            by_tag.entry(tag.clone()).or_default().push(entity);
            let offered = ctx.places(&def.id, tag);
            *places.entry(tag.as_str()).or_default() += offered;
            if works {
                *working_places.entry(tag.as_str()).or_default() += offered;
            }
        }
    }
    let count = |tag: &str| by_tag.get(tag).map_or(0, |e| e.len()) as u16;
    let working = |tag: &str| {
        by_tag
            .get(tag)
            .map_or(0, |e| e.iter().filter(|&&entity| !broken(entity)).count()) as u16
    };
    let place_count = |tag: &str| places.get(tag).copied().unwrap_or(0);
    let working_place_count = |tag: &str| working_places.get(tag).copied().unwrap_or(0);

    // Boundary edges: walled, a doorway, the end of stairs, an entrance, or
    // a gap.
    let level = record.level();
    let mut entrances = Vec::new();
    let mut stairs_edges: BTreeSet<Edge> = BTreeSet::new();
    let mut stairs_entrance = |entrances: &mut Vec<Entrance>, edge: Edge, side: Side| {
        if stairs_edges.insert(edge) {
            entrances.push(single(edge, side, EntranceKind::Stairs));
        }
    };
    // Stairs in the room lead out of it, up or down.
    for flight in &flights {
        for column in flight.columns() {
            if inside(column.entry) && !ctx.has_solid_wall(column.front_edge()) {
                let side = side_of(column.entry, column.front).expect("neighbours");
                stairs_entrance(&mut entrances, column.front_edge(), side);
            }
        }
    }
    let mut entrance_edges: BTreeMap<(Side, i32), Vec<i32>> = BTreeMap::new();
    let mut gaps = [0u16; 4];
    for tile in record.tiles() {
        for (i, side) in Side::ALL.into_iter().enumerate() {
            let outside = side.neighbour(tile);
            if inside(outside) {
                continue;
            }
            let edge = side.edge_of(tile);
            if ctx.has_solid_wall(edge) {
                continue;
            }
            if ctx.stairs_end(tile, edge) {
                stairs_entrance(&mut entrances, edge, side);
                continue;
            }
            let open = !ctx.blocked(tile) && ctx.standable(outside);
            if ctx.data.wall_passable(ctx.grid.wall(edge)) {
                // A doorway encloses like a wall, and is a way in if it can
                // be walked through.
                if open {
                    entrances.push(single(edge, side, EntranceKind::Doorway));
                }
                continue;
            }
            if open {
                let (line, along) = match edge.axis {
                    EdgeAxis::X => (edge.z, edge.x),
                    EdgeAxis::Z => (edge.x, edge.z),
                };
                entrance_edges.entry((side, line)).or_default().push(along);
            } else {
                gaps[i] += 1;
            }
        }
    }
    for ((side, line), mut along) in entrance_edges {
        along.sort_unstable();
        let mut start = along[0];
        let mut len = 1u16;
        let mut push = |start: i32, len: u16| {
            let (x, z) = match side.axis() {
                EdgeAxis::X => (start, line),
                EdgeAxis::Z => (line, start),
            };
            entrances.push(Entrance {
                run: WallRun {
                    start: Vertex::new(x, z, level),
                    axis: side.axis(),
                    len,
                },
                side,
                kind: EntranceKind::Gap,
            });
        };
        for &at in &along[1..] {
            if at == start + len as i32 {
                len += 1;
            } else {
                push(start, len);
                start = at;
                len = 1;
            }
        }
        push(start, len);
    }
    // By side, then along each line, as the checklist reads them.
    entrances.sort_by_key(|e| {
        let (line, along) = match e.run.axis {
            EdgeAxis::X => (e.run.start.z, e.run.start.x),
            EdgeAxis::Z => (e.run.start.x, e.run.start.z),
        };
        (e.side, line, along, e.kind as u8)
    });
    let reachable = entrances
        .iter()
        .any(|e| e.inside_tiles().any(|tile| ctx.reaches_outdoors(tile)));

    let Some(def) = ctx.data.room_type(record.kind()) else {
        return Evaluation {
            stats: RoomStats {
                area,
                widest,
                objects: objects.len() as u16,
                straddling,
                ..default()
            },
            status: RoomStatus {
                working: false,
                problems: vec![RoomProblem::UnknownType(record.kind().to_owned())],
            },
            objects,
            by_tag,
            entrances,
            serves: Vec::new(),
            reachable,
            kitchen: None,
            cooks_for: BTreeSet::new(),
        };
    };

    // Kitchens next door: the one that cooks for this room, or the rooms
    // this kitchen cooks for.
    let fed = ctx.data.rooms.iter().any(|t| t.is_kitchen_for(&def.id));
    let mut kitchen = None;
    let mut cooks_for = BTreeSet::new();
    if fed || def.is_kitchen() {
        let neighbours = open_neighbours(ctx, record);
        if def.is_kitchen() {
            cooks_for = neighbours
                .iter()
                .copied()
                .filter(|&other| {
                    others
                        .kind_and_working(other)
                        .is_some_and(|(kind, _)| def.is_kitchen_for(kind))
                })
                .collect();
        }
        if fed {
            let kitchens: Vec<(RoomId, bool)> = neighbours
                .iter()
                .filter_map(|&other| {
                    let (kind, working) = others.kind_and_working(other)?;
                    ctx.data
                        .room_type(kind)
                        .is_some_and(|t| t.is_kitchen_for(&def.id))
                        .then_some((other, working))
                })
                .collect();
            kitchen = kitchens
                .iter()
                .find(|(_, working)| *working)
                .or(kitchens.first())
                .map(|&(other, _)| other);
        }
    }
    let kitchen_working = kitchen
        .and_then(|k| others.kind_and_working(k))
        .is_some_and(|(_, working)| working);
    // Short of objects the kitchen would stand in for, with the kitchen
    // not working.
    let mut kitchen_short = false;

    // The checklist, in a stable order.
    let mut problems = Vec::new();
    if usable_area < def.min_tiles {
        problems.push(RoomProblem::TooSmall {
            tiles: usable_area,
            min: def.min_tiles,
        });
    }
    if widest < def.min_width {
        problems.push(RoomProblem::TooNarrow {
            width: widest,
            min: def.min_width,
        });
    }
    for need in &def.required {
        if need.from_kitchen && kitchen_working {
            continue;
        }
        let have = count(&need.tag);
        if need.from_kitchen && kitchen.is_some() && working(&need.tag) < need.count {
            kitchen_short = true;
            continue;
        }
        if have < need.count {
            problems.push(RoomProblem::MissingObjects {
                tag: need.tag.clone(),
                label: need.label(),
                plural: need.plural(),
                have,
                need: need.count,
            });
        }
        let works = working(&need.tag);
        if works < need.count && works < have {
            let broken_here: Vec<Entity> = by_tag
                .get(&need.tag)
                .into_iter()
                .flatten()
                .copied()
                .filter(|&entity| broken(entity))
                .collect();
            let name = broken_here
                .first()
                .and_then(|&entity| ctx.objects.get(entity))
                .and_then(|object| ctx.data.object(&object.def))
                .map_or_else(|| need.label(), |def| def.name.to_lowercase());
            // One by its own name; several, which may differ, by the need's.
            problems.push(RoomProblem::OutOfOrder {
                tag: need.tag.clone(),
                plural: need.plural(),
                name,
                broken: broken_here.len() as u16,
            });
        }
    }
    if kitchen_short {
        problems.push(RoomProblem::KitchenNotWorking);
    }
    if def.enclosure == Enclosure::Enclosed {
        for (i, side) in Side::ALL.into_iter().enumerate() {
            if gaps[i] > 0 {
                problems.push(RoomProblem::NeedsWall {
                    side,
                    gaps: gaps[i],
                });
            }
        }
        for entrance in &entrances {
            if entrance.width() > def.max_entrance_width as u16 {
                problems.push(RoomProblem::EntranceTooWide {
                    side: entrance.side,
                    width: entrance.width(),
                    max: def.max_entrance_width,
                });
            }
        }
    }
    if entrances.is_empty() {
        problems.push(RoomProblem::NoEntrance);
    } else if !reachable {
        problems.push(RoomProblem::Unreachable);
    }
    // Staff: the type's count, or one for each object that needs working,
    // if that is more.
    let operated = objects
        .iter()
        .filter(|&&entity| {
            ctx.objects
                .get(entity)
                .and_then(|object| ctx.data.object(&object.def))
                .is_some_and(|object| object.operated)
        })
        .count();
    let staff_needed = def.staff.as_ref().map_or(0, |staff| {
        staff.count.max(operated.min(u8::MAX as usize) as u8)
    });
    // Cooking from the kitchen next door: its staff are the kitchen's
    // business.
    let kitchen_staffs = kitchen.is_some() && (kitchen_working || kitchen_short);
    if let Some(staff) = &def.staff
        && record.inputs().staff < staff_needed
        && !kitchen_staffs
    {
        problems.push(RoomProblem::NoStaff {
            role: staff.role.clone(),
            have: record.inputs().staff,
            need: staff_needed,
        });
    }

    // Statistics. Broken objects serve nobody.
    let service_points = objects
        .iter()
        .filter(|&&entity| {
            !broken(entity)
                && ctx
                    .objects
                    .get(entity)
                    .and_then(|object| ctx.data.object(&object.def))
                    .is_some_and(|object| def.service.iter().any(|tag| object.has_tag(tag)))
        })
        .count() as u16;
    let capacity = def
        .serves
        .iter()
        .map(|&need| {
            let rules: Vec<_> = def.capacity.iter().filter(|r| r.need == need).collect();
            let places = if rules.is_empty() {
                service_points
            } else {
                rules
                    .iter()
                    .map(|rule| working_place_count(&rule.tag).saturating_mul(rule.per))
                    .fold(0u16, u16::saturating_add)
            };
            let places = if need == RoomNeed::Toilet { places.min(1) } else { places };
            NeedCapacity { need, places }
        })
        .collect();
    let furnishing = def
        .optional
        .iter()
        .map(|f| f.points.saturating_mul(working(&f.tag).min(f.max) as i16))
        .fold(0i16, i16::saturating_add)
        .clamp(-FURNISHING_MAX, FURNISHING_MAX);
    let min = def.min_tiles.max(1);
    let space = (area.saturating_sub(min) as i64 * SPACE_MAX as i64 / min as i64)
        .min(SPACE_MAX as i64) as i16;
    let inputs = record.inputs();
    let total = (QUALITY_BASE as i32
        + furnishing as i32
        + space as i32
        + inputs.cleanliness as i32
        + inputs.research as i32)
        .clamp(0, 100) as u8;
    let stats = RoomStats {
        area,
        widest,
        objects: objects.len() as u16,
        straddling,
        tags: by_tag
            .keys()
            .map(|tag| TagCount {
                tag: tag.clone(),
                objects: count(tag),
                places: place_count(tag),
            })
            .collect(),
        seats: place_count("seat"),
        service_points,
        capacity,
        staff: inputs.staff,
        staff_needed,
        out_of_order: objects.iter().filter(|&&entity| broken(entity)).count() as u16,
        quality: RoomQuality {
            base: QUALITY_BASE,
            furnishing,
            space,
            cleanliness: inputs.cleanliness,
            research: inputs.research,
            total,
        },
        kitchen,
    };
    Evaluation {
        objects,
        by_tag,
        entrances,
        status: RoomStatus {
            working: problems.is_empty(),
            problems,
        },
        stats,
        serves: def.serves.clone(),
        reachable,
        kitchen,
        cooks_for,
    }
}

/// An entrance of one edge.
fn single(edge: Edge, side: Side, kind: EntranceKind) -> Entrance {
    Entrance {
        run: WallRun {
            start: edge.start(),
            axis: edge.axis,
            len: 1,
        },
        side,
        kind,
    }
}

/// The side of `from` that `to`, a neighbour on its level, is across.
fn side_of(from: TilePos, to: TilePos) -> Option<Side> {
    Side::ALL
        .into_iter()
        .find(|side| side.neighbour(from) == to)
}

impl EvalContext<'_> {
    /// Whether a solid wall, not a doorway, stands on `edge`.
    pub fn has_solid_wall(&self, edge: Edge) -> bool {
        let wall = self.grid.wall(edge);
        !wall.is_none() && !self.data.wall_passable(wall)
    }

    /// Whether `edge`, beside room tile `tile`, is where stairs are walked
    /// onto or off: `tile` is a column's entry and `edge` its front edge,
    /// or `tile` its landing and `edge` its back edge.
    fn stairs_end(&self, tile: TilePos, edge: Edge) -> bool {
        let [a, b] = edge.tiles();
        let across = if a == tile { b } else { a };
        let foot = self.stairs_on(across).is_some_and(|flight| {
            flight
                .columns()
                .any(|c| c.entry == tile && c.front_edge() == edge)
        });
        foot || across.level.checked_sub(1).is_some_and(|below| {
            self.stairs_on(across.with_level(below)).is_some_and(|flight| {
                flight
                    .columns()
                    .any(|c| c.landing == tile && c.back_edge() == edge)
            })
        })
    }
}

/// The side of the largest square of tiles inside `bounds` for which
/// `inside` holds everywhere.
pub fn widest_square(bounds: TileRect, inside: impl Fn(TilePos) -> bool) -> u8 {
    let w = bounds.width().max(0) as usize;
    let d = bounds.depth().max(0) as usize;
    if w == 0 || d == 0 {
        return 0;
    }
    let mut row = vec![0u16; w];
    let mut best = 0u16;
    for dz in 0..d {
        let mut diagonal = 0u16;
        for dx in 0..w {
            let above = row[dx];
            let tile = TilePos::new(bounds.min_x + dx as i32, bounds.min_z + dz as i32, bounds.level);
            row[dx] = if inside(tile) {
                let left = if dx > 0 { row[dx - 1] } else { 0 };
                1 + above.min(left).min(diagonal)
            } else {
                0
            };
            diagonal = above;
            best = best.max(row[dx]);
        }
    }
    best.min(u8::MAX as u16) as u8
}

/// Rooms created this frame: they announce `Created`, not `Changed`.
#[derive(Resource, Default, Debug)]
pub(crate) struct FreshRooms(pub BTreeSet<RoomId>);

/// Works out every dirty room, publishes the result on its entity and
/// announces what changed. Kitchens go first, since the rooms they cook for
/// read whether they work; those rooms are added whenever a kitchen starts
/// or stops working or the rooms next to it change.
pub(crate) fn recompute_dirty(
    mut rooms: ResMut<Rooms>,
    mut fresh: ResMut<FreshRooms>,
    grid: Res<Grid>,
    site: Option<Res<Site>>,
    data: Res<GameData>,
    objects: Res<ObjectIndex>,
    map: Res<RoomMap>,
    metas: Option<Res<ModelMetas>>,
    nav: Option<Res<NavGrid>>,
    broken: Query<(), With<OutOfOrder>>,
    mut components: Query<(
        &mut Room,
        &mut RoomShape,
        &mut RoomStatus,
        &mut RoomEntrances,
        &mut RoomStats,
    )>,
    mut changed: MessageWriter<RoomChanged>,
) {
    if rooms.dirty.is_empty() {
        fresh.0.clear();
        return;
    }
    let ctx = EvalContext {
        grid: &grid,
        site: site.as_deref(),
        data: &data,
        objects: &objects,
        map: &map,
        metas: metas.as_deref(),
        nav: nav.as_deref(),
    };
    let is_kitchen = |rooms: &Rooms, id: RoomId| {
        rooms
            .get(id)
            .and_then(|record| data.room_type(record.kind()))
            .is_some_and(|def| def.is_kitchen())
    };
    let mut dirty = rooms.take_dirty();
    // A room that is no longer a kitchen leaves the rooms it cooked for.
    let orphaned: Vec<RoomId> = dirty
        .iter()
        .filter(|&&id| !is_kitchen(&rooms, id))
        .flat_map(|&id| rooms.supplied_by(id).collect::<Vec<_>>())
        .collect();
    dirty.extend(orphaned);
    let (kitchens, mut rest): (BTreeSet<RoomId>, BTreeSet<RoomId>) =
        dirty.into_iter().partition(|&id| is_kitchen(&rooms, id));
    let mut pass = |rooms: &mut Rooms, id: RoomId| -> Option<(bool, bool, BTreeSet<RoomId>)> {
        let record = rooms.get(id)?;
        let eval = evaluate_with(&ctx, record, |entity| broken.contains(entity), &*rooms);
        let was_working = record.status().working;
        let old_kitchen = record.kitchen;
        let cooks_for = eval.cooks_for;
        let record = rooms.get_mut(id).expect("checked above");
        let old_objects = std::mem::replace(&mut record.objects, eval.objects);
        record.by_tag = eval.by_tag;
        record.entrances = eval.entrances;
        record.status = eval.status;
        record.stats = eval.stats;
        record.serves = eval.serves;
        record.reachable = eval.reachable;
        record.kitchen = eval.kitchen;
        record.revision += 1;
        let working = record.status.working;
        let entity = record.entity;
        let new_kitchen = record.kitchen;
        let new_objects = record.objects.clone();
        let mut any = false;
        if let Ok((mut room, mut shape, mut status, mut entrances, mut stats)) =
            components.get_mut(entity)
        {
            any |= room.set_if_neq(record.room());
            any |= shape.set_if_neq(record.shape());
            any |= status.set_if_neq(record.status.clone());
            any |= entrances.set_if_neq(RoomEntrances(record.entrances.clone()));
            any |= stats.set_if_neq(record.stats.clone());
        }
        rooms.reindex_objects(id, &old_objects, &new_objects);
        rooms.reindex_serving(id);
        rooms.relink(id, old_kitchen, new_kitchen);
        rooms.count_recompute();

        let is_new = fresh.0.remove(&id);
        if any && !is_new {
            changed.write(RoomChanged {
                room: id,
                change: RoomChange::Changed,
            });
        }
        match (was_working, working) {
            (false, true) => {
                changed.write(RoomChanged {
                    room: id,
                    change: RoomChange::StartedWorking,
                });
            }
            (true, false) => {
                changed.write(RoomChanged {
                    room: id,
                    change: RoomChange::StoppedWorking,
                });
            }
            _ => {}
        }
        Some((was_working, working, cooks_for))
    };
    for id in kitchens {
        let before: BTreeSet<RoomId> = rooms.supplied_by(id).collect();
        let Some((was_working, working, next_door)) = pass(&mut rooms, id) else {
            continue;
        };
        if was_working != working {
            rest.extend(before.union(&next_door).copied());
        } else {
            rest.extend(before.symmetric_difference(&next_door).copied());
        }
    }
    for id in rest {
        pass(&mut rooms, id);
    }
    fresh.0.clear();
}
