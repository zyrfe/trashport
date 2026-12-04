//! Shared types for the `rooms` crate: designated areas of floor with a type,
//! what each type requires, and whether a room is working.
//!
//! A room is a connected set of floored tiles on one level, designated by a
//! player with a type from `assets/data/rooms.ron` ([`RoomTypeDef`]). It is
//! not defined by walls: bays are often open-fronted. Only types with
//! [`Enclosure::Enclosed`] must be walled in, with doorways or narrow gaps
//! in the walls as entrances.
//!
//! The `rooms` crate registers these types with replicon and owns the rules.
//! Each room is one replicated entity carrying [`Room`], [`RoomShape`],
//! [`RoomStatus`], [`RoomEntrances`] and [`RoomStats`]. Which room each tile
//! belongs to is chunked per-tile storage (`rooms::RoomMap`), replicated like
//! the grid; tiles are never entities.
//!
//! Clients change rooms only by sending [`RoomCommand`]s. Other crates on the
//! server feed staffing and quality in with [`SetRoomStaff`] and
//! [`SetRoomQuality`], and hear about changes through [`RoomChanged`].

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::build::{BuildCommand, WallId};
use crate::coords::{Edge, EdgeAxis, LEVEL_HEIGHT, Level, TilePos, TileRect, Vertex, WallRun};
use crate::jobs::StaffRole;
use crate::players::PlayerId;

/// Identifies one room. Ids start at 1 and are never reused in a game. In
/// per-tile storage, [`RoomId::NONE`] (0) means the tile is in no room.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub struct RoomId(pub u32);

impl RoomId {
    pub const NONE: RoomId = RoomId(0);

    pub fn is_none(self) -> bool {
        self.0 == 0
    }

    /// `None` for [`RoomId::NONE`].
    pub fn some(self) -> Option<RoomId> {
        (!self.is_none()).then_some(self)
    }
}

/// A need a room can serve. The customer needs, plus staff breaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoomNeed {
    Thirst,
    Hunger,
    Toilet,
    Rest,
    Shopping,
    Fun,
    /// Staff on a break. Served by staff-only rooms.
    StaffBreak,
}

impl RoomNeed {
    pub const COUNT: usize = 7;
    pub const ALL: [RoomNeed; RoomNeed::COUNT] = [
        RoomNeed::Thirst,
        RoomNeed::Hunger,
        RoomNeed::Toilet,
        RoomNeed::Rest,
        RoomNeed::Shopping,
        RoomNeed::Fun,
        RoomNeed::StaffBreak,
    ];

    /// Position in [`RoomNeed::ALL`], for per-need arrays.
    pub const fn index(self) -> usize {
        self as usize
    }

    pub fn label(self) -> &'static str {
        match self {
            RoomNeed::Thirst => "Thirst",
            RoomNeed::Hunger => "Hunger",
            RoomNeed::Toilet => "Toilet",
            RoomNeed::Rest => "Rest",
            RoomNeed::Shopping => "Shopping",
            RoomNeed::Fun => "Fun",
            RoomNeed::StaffBreak => "Staff break",
        }
    }
}

/// A side of a room or rectangle, named by the way it faces outwards.
/// North is -Z and west is -X, as in [`crate::coords`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    North,
    East,
    South,
    West,
}

impl Side {
    pub const ALL: [Side; 4] = [Side::North, Side::East, Side::South, Side::West];

    /// One tile step outwards.
    pub fn step(self) -> IVec2 {
        match self {
            Side::North => IVec2::new(0, -1),
            Side::East => IVec2::new(1, 0),
            Side::South => IVec2::new(0, 1),
            Side::West => IVec2::new(-1, 0),
        }
    }

    pub fn opposite(self) -> Side {
        match self {
            Side::North => Side::South,
            Side::East => Side::West,
            Side::South => Side::North,
            Side::West => Side::East,
        }
    }

    /// Lowercase, for messages: "north".
    pub fn label(self) -> &'static str {
        match self {
            Side::North => "north",
            Side::East => "east",
            Side::South => "south",
            Side::West => "west",
        }
    }

    /// The edge on this side of `tile`.
    pub fn edge_of(self, tile: TilePos) -> Edge {
        match self {
            Side::North => tile.north_edge(),
            Side::East => tile.east_edge(),
            Side::South => tile.south_edge(),
            Side::West => tile.west_edge(),
        }
    }

    /// The tile across this side of `tile`.
    pub fn neighbour(self, tile: TilePos) -> TilePos {
        let step = self.step();
        tile.offset(step.x, step.y)
    }

    /// The axis of the edges on this side: north and south edges run along X.
    pub fn axis(self) -> EdgeAxis {
        match self {
            Side::North | Side::South => EdgeAxis::X,
            Side::East | Side::West => EdgeAxis::Z,
        }
    }

    /// The straight run of edges along this side of `rect`, from its
    /// minimum end.
    pub fn run_of(self, rect: TileRect) -> WallRun {
        let level = rect.level;
        let (start, len) = match self {
            Side::North => (Vertex::new(rect.min_x, rect.min_z, level), rect.width()),
            Side::South => (Vertex::new(rect.min_x, rect.max_z + 1, level), rect.width()),
            Side::West => (Vertex::new(rect.min_x, rect.min_z, level), rect.depth()),
            Side::East => (Vertex::new(rect.max_x + 1, rect.min_z, level), rect.depth()),
        };
        WallRun {
            start,
            axis: self.axis(),
            len: len.max(0) as u16,
        }
    }
}

/// Whether a room type must be walled in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Enclosure {
    /// Walls are the player's choice. Open-fronted bays are fine.
    #[default]
    Open,
    /// Every boundary edge needs a wall or a doorway, except gaps used as
    /// entrances no wider than the type's `max_entrance_width`. It needs at
    /// least one way in: a doorway, such a gap, or the end of stairs.
    Enclosed,
}

/// A required object: at least `count` objects with `tag`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ObjectNeed {
    /// An object tag from `objects.ron`.
    pub tag: String,
    #[serde(default = "one_u16")]
    pub count: u16,
    /// What the checklist calls one such object. Defaults to the tag.
    #[serde(default)]
    pub label: Option<String>,
    /// What the checklist calls several. Defaults to the label plus "s".
    #[serde(default)]
    pub plural: Option<String>,
    /// A working kitchen next door (a room type whose `kitchen_for` names
    /// this one) stands in for these objects, and for the room's staff: a
    /// diner with a back kitchen needs no cooker of its own.
    #[serde(default)]
    pub from_kitchen: bool,
}

impl ObjectNeed {
    pub fn label(&self) -> String {
        self.label
            .clone()
            .unwrap_or_else(|| self.tag.replace('_', " "))
    }

    pub fn plural(&self) -> String {
        self.plural
            .clone()
            .unwrap_or_else(|| format!("{}s", self.label()))
    }
}

/// An optional object that raises a room's quality: `points` for each
/// object with `tag`, counting at most `max` of them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Furnishing {
    pub tag: String,
    pub points: i16,
    #[serde(default = "one_u16")]
    pub max: u16,
}

/// Staff a room type needs to work.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StaffNeed {
    /// The staff role's id, such as "clerk" or "cook": a [`StaffRole::id`].
    /// The rooms crate checks it names a role that works in rooms when the
    /// data loads.
    pub role: String,
    /// The fewest it needs. It needs one for each object in it that is
    /// `operated` too, if that is more: see [`RoomStats::staff_needed`].
    #[serde(default = "one_u8")]
    pub count: u8,
}

impl StaffNeed {
    /// The role `role` names, if it names one.
    pub fn staff_role(&self) -> Option<StaffRole> {
        StaffRole::from_id(&self.role)
    }
}

/// How many customers a room serves at once for one need: `per` for every
/// place offered by objects with `tag` (see [`RoomStats::places`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CapacityRule {
    pub need: RoomNeed,
    pub tag: String,
    #[serde(default = "one_u16")]
    pub per: u16,
}

/// An entry in `assets/data/rooms.ron`: a kind of room the player can
/// designate.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RoomTypeDef {
    /// Stable id, used in commands and save files.
    pub id: String,
    /// Display name.
    pub name: String,
    /// One line of flavour for the UI.
    pub description: String,
    /// sRGB tint for the room's floor in the client.
    pub color: (u8, u8, u8),
    /// Fewest tiles the room may have and work.
    #[serde(default = "one_u32")]
    pub min_tiles: u32,
    /// The room must contain a square of floor this many tiles on a side.
    #[serde(default = "one_u8")]
    pub min_width: u8,
    /// Objects it must contain, by tag.
    #[serde(default)]
    pub required: Vec<ObjectNeed>,
    /// Objects that raise its quality, by tag.
    #[serde(default)]
    pub optional: Vec<Furnishing>,
    /// Needs a working room of this type serves.
    #[serde(default)]
    pub serves: Vec<RoomNeed>,
    /// How capacity per served need is counted. A served need with no rule
    /// gets one place per service point.
    #[serde(default)]
    pub capacity: Vec<CapacityRule>,
    /// Tags of the objects where customers are served (counters, toilets).
    /// Each such object is one service point.
    #[serde(default)]
    pub service: Vec<String>,
    /// Staff the room needs to work, if any.
    #[serde(default)]
    pub staff: Option<StaffNeed>,
    #[serde(default)]
    pub enclosure: Enclosure,
    /// For enclosed types: the widest an entrance may be, in tiles.
    #[serde(default = "two_u8")]
    pub max_entrance_width: u8,
    /// Credits per tile to designate. Charging is the economy's call
    /// through the rooms crate's request hook.
    #[serde(default)]
    pub cost_per_tile: i64,
    /// Only staff use it.
    #[serde(default)]
    pub staff_only: bool,
    /// Names given to new rooms of this type, in order, while unused.
    #[serde(default)]
    pub names: Vec<String>,
    /// How much faster than plain floor this kind of room gets dirty: 1 is
    /// the same, 2 twice as fast. Read by the cleanliness system.
    #[serde(default = "one_f32")]
    pub mess_multiplier: f32,
    /// Room types this one is a kitchen for. A room of one of them that
    /// shares an open edge or a doorway with a room of this type is
    /// supplied by it: this room's cooks cook its orders, and its cookers'
    /// meals are sold at its counter. See `ObjectNeed::from_kitchen`.
    #[serde(default)]
    pub kitchen_for: Vec<String>,
}

impl RoomTypeDef {
    /// The role of the staff it needs, if it needs any and the role is
    /// known.
    pub fn staff_role(&self) -> Option<StaffRole> {
        self.staff.as_ref().and_then(StaffNeed::staff_role)
    }

    pub fn serves(&self, need: RoomNeed) -> bool {
        self.serves.contains(&need)
    }

    /// Whether it is a kitchen for some room type.
    pub fn is_kitchen(&self) -> bool {
        !self.kitchen_for.is_empty()
    }

    /// Whether it is a kitchen for rooms of type `kind`.
    pub fn is_kitchen_for(&self, kind: &str) -> bool {
        self.kitchen_for.iter().any(|k| k == kind)
    }

    pub fn color_array(&self) -> [u8; 3] {
        [self.color.0, self.color.1, self.color.2]
    }
}

fn one_u8() -> u8 {
    1
}

fn two_u8() -> u8 {
    2
}

fn one_u16() -> u16 {
    1
}

fn one_u32() -> u32 {
    1
}

fn one_f32() -> f32 {
    1.0
}

// ---------------------------------------------------------------------------
// Replicated room components

/// A room's identity. Replicated, on the room's entity, with the other
/// `Room*` components.
#[derive(Component, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Room {
    pub id: RoomId,
    /// Room type id in `rooms.ron`.
    pub kind: String,
    /// Display name, chosen by the player or given from the type's names.
    pub name: String,
    /// The player who designated it, if a player did.
    pub owner: Option<PlayerId>,
    /// The level every one of its tiles is on.
    pub level: Level,
}

/// A room's extent. Replicated.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoomShape {
    pub tiles: u32,
    /// The bounding rectangle of its tiles.
    pub bounds: TileRect,
}

impl RoomShape {
    /// Straight-line distance in metres from the centre of `tile` to the
    /// nearest point of the bounds, counting levels at [`LEVEL_HEIGHT`].
    /// Zero for a tile inside the bounds.
    pub fn distance_from(&self, tile: TilePos) -> f32 {
        rect_distance(self.bounds, tile)
    }
}

/// Straight-line distance in metres from the centre of `tile` to the
/// nearest point of `rect` on its level's floor.
pub fn rect_distance(rect: TileRect, tile: TilePos) -> f32 {
    let x = tile.x as f32 + 0.5;
    let z = tile.z as f32 + 0.5;
    let dx = (rect.min_x as f32 - x).max(x - (rect.max_x + 1) as f32).max(0.0);
    let dz = (rect.min_z as f32 - z).max(z - (rect.max_z + 1) as f32).max(0.0);
    let dy = (rect.level as f32 - tile.level as f32) * LEVEL_HEIGHT;
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// Whether a room works and, if not, everything it is missing. Replicated,
/// so the UI can show `problems` as a checklist.
#[derive(Component, Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct RoomStatus {
    /// True exactly when `problems` is empty.
    pub working: bool,
    /// What stops it working, in a stable order: size, then objects (each
    /// required tag missing, then out of order), then walls and entrances,
    /// then reachability, then staff.
    pub problems: Vec<RoomProblem>,
}

/// One item on a room's checklist.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum RoomProblem {
    /// Its type is not in `rooms.ron`.
    UnknownType(String),
    /// Fewer tiles than the type's minimum.
    TooSmall { tiles: u32, min: u32 },
    /// The largest square of floor inside it is `width` on a side.
    TooNarrow { width: u8, min: u8 },
    /// Fewer objects with `tag` than required.
    MissingObjects {
        tag: String,
        /// The checklist name for one, and for several.
        label: String,
        plural: String,
        have: u16,
        need: u16,
    },
    /// An enclosed room has `gaps` unwalled edges facing `side` that are
    /// not usable entrances.
    NeedsWall { side: Side, gaps: u16 },
    /// An enclosed room's opening on `side` is wider than a doorway may be.
    EntranceTooWide { side: Side, width: u16, max: u8 },
    /// Nowhere a walker can step in from outside.
    NoEntrance,
    /// There are ways in, but none joins the rest of the port: walkers who
    /// arrive at the site's edge or on a landing pad cannot get there.
    Unreachable,
    /// Not enough staff of `role` assigned.
    NoStaff { role: String, have: u8, need: u8 },
    /// Required objects with `tag` are there but `broken` of them are out of
    /// order, leaving fewer working than the type needs. `name` is a broken
    /// object's own name in lower case, for one; `plural` the checklist's
    /// word for several of the tag.
    OutOfOrder {
        tag: String,
        name: String,
        plural: String,
        broken: u16,
    },
    /// It counts on the kitchen next door for its cooking, and that kitchen
    /// is not working.
    KitchenNotWorking,
}

impl RoomProblem {
    /// The checklist line, for example "Missing two tables".
    pub fn message(&self) -> String {
        match self {
            RoomProblem::UnknownType(kind) => format!("Unknown room type `{kind}`"),
            RoomProblem::TooSmall { tiles, min } => {
                format!("Too small: {tiles} tiles, needs at least {min}")
            }
            RoomProblem::TooNarrow { width, min } => format!(
                "Too narrow: needs a {min} by {min} space, the widest is {width} by {width}"
            ),
            RoomProblem::MissingObjects {
                label,
                plural,
                have,
                need,
                ..
            } => {
                let missing = need.saturating_sub(*have);
                if *have > 0 {
                    format!("{have} of {need} {plural} placed")
                } else if missing == 1 {
                    format!("Missing {} {label}", article(label))
                } else {
                    format!("Missing {} {plural}", number_word(missing as u32))
                }
            }
            RoomProblem::NeedsWall { side, .. } => {
                format!("Needs a wall on the {} side", side.label())
            }
            RoomProblem::EntranceTooWide { side, width, max } => format!(
                "Needs a wall on the {} side: the opening is {width} tiles wide, \
                 a doorway at most {max}",
                side.label()
            ),
            RoomProblem::NoEntrance => "Has no way in".to_owned(),
            RoomProblem::KitchenNotWorking => "The kitchen next door is not working".to_owned(),
            RoomProblem::Unreachable => "Cannot be reached".to_owned(),
            RoomProblem::OutOfOrder {
                name,
                plural,
                broken,
                ..
            } => {
                if *broken == 1 {
                    format!("The {name} is out of order")
                } else {
                    let count = number_word(*broken as u32);
                    let mut chars = count.chars();
                    let first = chars.next().map(|c| c.to_ascii_uppercase());
                    format!(
                        "{}{} {plural} are out of order",
                        first.map(String::from).unwrap_or_default(),
                        chars.as_str()
                    )
                }
            }
            RoomProblem::NoStaff { role, have, need } => {
                let role = role.replace('_', " ");
                if *have == 0 && *need == 1 {
                    format!("No {role} assigned")
                } else {
                    format!(
                        "Needs {} more {role}{}",
                        number_word(need.saturating_sub(*have) as u32),
                        if need.saturating_sub(*have) == 1 { "" } else { "s" }
                    )
                }
            }
        }
    }
}

impl std::fmt::Display for RoomProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

fn article(word: &str) -> &'static str {
    match word.chars().next().map(|c| c.to_ascii_lowercase()) {
        Some('a' | 'e' | 'i' | 'o' | 'u') => "an",
        _ => "a",
    }
}

/// "two" for 2, up to ten; digits after.
pub fn number_word(n: u32) -> String {
    const WORDS: [&str; 11] = [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ];
    WORDS
        .get(n as usize)
        .map_or_else(|| n.to_string(), |w| (*w).to_owned())
}

/// A place a walker can step into the room from outside it, across the
/// room's boundary: a straight run of unwalled edges with walkable tiles on
/// both sides (an open front, or a gap in a wall), a doorway, or the end of
/// stairs, where walkers come up or down into the room.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Entrance {
    /// The edges, from the minimum end. One edge for a doorway or stairs.
    pub run: WallRun,
    /// The way it faces out of the room.
    pub side: Side,
    /// What the opening is.
    #[serde(default)]
    pub kind: EntranceKind,
}

/// What an [`Entrance`] is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EntranceKind {
    /// Edges with no wall. Its outside tiles are walkable.
    #[default]
    Gap,
    /// One doorway, a passable wall type. Its outside tile is walkable.
    Doorway,
    /// The foot or the top of stairs, with or without a doorway across it.
    /// Its inside tile is the stairs' entry or landing, and its outside tile
    /// is the stair tile or the stairwell walkers cross on the way.
    Stairs,
}

impl Entrance {
    /// Width in tiles.
    pub fn width(&self) -> u16 {
        self.run.len
    }

    pub fn edges(&self) -> impl Iterator<Item = Edge> + use<> {
        self.run.edges()
    }

    /// The room tiles along the entrance.
    pub fn inside_tiles(&self) -> impl Iterator<Item = TilePos> + use<> {
        let side = self.side;
        self.run.edges().map(move |edge| inside_of(edge, side))
    }

    /// The tiles just outside, where a walker steps in from.
    pub fn outside_tiles(&self) -> impl Iterator<Item = TilePos> + use<> {
        let side = self.side;
        self.run
            .edges()
            .map(move |edge| side.neighbour(inside_of(edge, side)))
    }

    /// World position of the middle of the entrance, on the floor.
    pub fn center(&self) -> Vec3 {
        let first = self.run.start.world();
        let along = match self.run.axis {
            EdgeAxis::X => Vec3::X,
            EdgeAxis::Z => Vec3::Z,
        };
        first + along * (self.run.len as f32 * 0.5)
    }

    /// Straight-line distance in metres from the centre of `tile` to the
    /// nearest point of the entrance's edges, levels counted at
    /// [`LEVEL_HEIGHT`].
    pub fn distance_from(&self, tile: TilePos) -> f32 {
        let start = self.run.start.world();
        let len = self.run.len as f32;
        let (x0, z0, x1, z1) = match self.run.axis {
            EdgeAxis::X => (start.x, start.z, start.x + len, start.z),
            EdgeAxis::Z => (start.x, start.z, start.x, start.z + len),
        };
        let (x, z) = (tile.x as f32 + 0.5, tile.z as f32 + 0.5);
        let dx = (x0 - x).max(x - x1).max(0.0);
        let dz = (z0 - z).max(z - z1).max(0.0);
        let dy = (self.run.start.level as f32 - tile.level as f32) * LEVEL_HEIGHT;
        (dx * dx + dy * dy + dz * dz).sqrt()
    }
}

/// The room-side tile of a boundary edge facing `side`.
fn inside_of(edge: Edge, side: Side) -> TilePos {
    let [a, b] = edge.tiles();
    match side {
        // The room is south of a north-facing X edge: the edge's owner.
        Side::North | Side::West => b,
        Side::South | Side::East => a,
    }
}

/// A room's entrances. Replicated.
#[derive(Component, Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomEntrances(pub Vec<Entrance>);

/// Objects with one tag in a room.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagCount {
    pub tag: String,
    /// Objects carrying the tag.
    pub objects: u16,
    /// Places they offer: one per `<tag>_N` socket in each model (a bench
    /// with `seat_1` to `seat_3` is three seats), or one for a model with
    /// no such socket.
    pub places: u16,
}

/// How many customers a room serves at once for one need.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NeedCapacity {
    pub need: RoomNeed,
    pub places: u16,
}

/// What a room's quality is made of. Each term is in points; `total` is
/// their sum clamped to 0..=100.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomQuality {
    /// What every room starts from.
    pub base: i16,
    /// From the type's optional objects, decor and signs.
    pub furnishing: i16,
    /// From floor beyond the type's minimum.
    pub space: i16,
    /// Fed in by the cleanliness system through [`SetRoomQuality`]. 0 until then.
    pub cleanliness: i16,
    /// Fed in by research through [`SetRoomQuality`]. 0 until then.
    pub research: i16,
    pub total: u8,
}

/// Published statistics of a room, for the UI and for the crates that run
/// customers, staff and income. Replicated. Recomputed with the status.
#[derive(Component, Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct RoomStats {
    /// Tiles.
    pub area: u32,
    /// Side of the largest square of floor inside the room.
    pub widest: u8,
    /// Objects wholly inside the room.
    pub objects: u16,
    /// Objects partly inside. They count for no room.
    pub straddling: u16,
    /// Objects inside the room by tag, sorted by tag. An object with two
    /// tags counts under both.
    pub tags: Vec<TagCount>,
    /// Places offered by objects tagged `seat`.
    pub seats: u16,
    /// Objects carrying one of the type's service tags.
    pub service_points: u16,
    /// Per served need, in the type's order.
    pub capacity: Vec<NeedCapacity>,
    /// Staff assigned, as last reported with [`SetRoomStaff`].
    pub staff: u8,
    /// Staff of its type's role it needs to work: the type's `count`, or one
    /// for each `operated` object in it if that is more. 0 for a type that
    /// needs no staff.
    #[serde(default)]
    pub staff_needed: u8,
    /// Objects inside that are out of order.
    pub out_of_order: u16,
    pub quality: RoomQuality,
    /// The kitchen next door that cooks for it, if any (see
    /// `RoomTypeDef::kitchen_for`), working or not.
    #[serde(default)]
    pub kitchen: Option<RoomId>,
}

impl RoomStats {
    /// Objects carrying `tag`.
    pub fn count(&self, tag: &str) -> u16 {
        self.tag(tag).map_or(0, |t| t.objects)
    }

    /// Places offered by objects carrying `tag`.
    pub fn places(&self, tag: &str) -> u16 {
        self.tag(tag).map_or(0, |t| t.places)
    }

    pub fn tag(&self, tag: &str) -> Option<&TagCount> {
        self.tags
            .binary_search_by(|t| t.tag.as_str().cmp(tag))
            .ok()
            .map(|i| &self.tags[i])
    }

    /// Customers served at once for `need`; 0 if the room does not serve it.
    pub fn capacity(&self, need: RoomNeed) -> u16 {
        self.capacity
            .iter()
            .find(|c| c.need == need)
            .map_or(0, |c| c.places)
    }
}

// ---------------------------------------------------------------------------
// Commands and messages

/// Longest room name, in characters.
pub const MAX_ROOM_NAME: usize = 32;

/// A client's request to change rooms. The server validates it and applies
/// it or answers with [`crate::feedback::CommandRejected`].
///
/// Registered as a replicon client message by the `rooms` crate.
#[derive(Message, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum RoomCommand {
    /// Make every tile of `rect` a new room of type `kind`. Every tile needs
    /// floor and must be in no other room. Named from the type's names when
    /// `name` is `None`.
    Designate {
        rect: TileRect,
        kind: String,
        name: Option<String>,
    },
    /// Add the tiles of `rect` to `room`. Tiles already in it are skipped;
    /// the rest need floor, must be in no other room and must touch it.
    Extend { room: RoomId, rect: TileRect },
    /// Take the tiles of `rect` out of `room`. Refused if what is left would
    /// be in pieces. A room with nothing left is deleted.
    Shrink { room: RoomId, rect: TileRect },
    /// Change the room's type.
    SetType { room: RoomId, kind: String },
    Rename { room: RoomId, name: String },
    /// Undesignate the room. Its floor and objects stay.
    Delete { room: RoomId },
}

impl RoomCommand {
    /// The room acted on, if the command names one.
    pub fn room(&self) -> Option<RoomId> {
        match self {
            RoomCommand::Designate { .. } => None,
            RoomCommand::Extend { room, .. }
            | RoomCommand::Shrink { room, .. }
            | RoomCommand::SetType { room, .. }
            | RoomCommand::Rename { room, .. }
            | RoomCommand::Delete { room } => Some(*room),
        }
    }
}

/// Server only: the staff crate reports how many staff of the room type's
/// role are assigned to `room`. Rooms that need staff stay not working until
/// enough are. Registered by the `rooms` crate.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetRoomStaff {
    pub room: RoomId,
    pub staff: u8,
}

/// Server only: on an `operated` object while a staff member is working it,
/// such as a researcher at a Tinkering Bench. The staff crate adds and
/// removes it each tick; the crates that care what the object does read it.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Operated;

/// Where outside quality points come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum QualitySource {
    Cleanliness,
    Research,
}

/// Server only: another crate sets one term of a room's quality (see
/// [`RoomQuality`]). The latest value per source stands. Registered by the
/// `rooms` crate.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetRoomQuality {
    pub room: RoomId,
    pub source: QualitySource,
    pub points: i16,
}

/// What happened to a room, in [`RoomChanged`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RoomChange {
    /// Designated. Its first status follows in the same frame.
    Created,
    /// Its tiles, type, name, objects, entrances, status or statistics changed.
    Changed,
    /// It now works. Sent after `Changed`.
    StartedWorking,
    /// It stopped working. Sent after `Changed`.
    StoppedWorking,
    /// Undesignated, or all its floor went. Its entity is gone.
    Deleted,
}

/// Server only: a room changed. Written in `PostUpdate`, after the change
/// and its status recompute. Registered by the `rooms` crate.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoomChanged {
    pub room: RoomId,
    pub change: RoomChange,
}

// ---------------------------------------------------------------------------
// Blocking out bays

/// Where [`bay_walls`] puts doorways in one side: `width` one-tile doorways
/// side by side, starting `offset` tiles from the side's minimum end (west
/// for north and south sides, north for east and west sides).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Doorway {
    pub side: Side,
    pub offset: u16,
    pub width: u16,
}

/// The wall commands that enclose `rect`, leaving the `open` sides without
/// walls, with the standard doorway ([`WallId::DOORWAY`]) at `door`. The
/// client sends them as ordinary build commands, so walls and doorways are
/// validated and charged as usual. See [`bay_walls_with`] for another
/// doorway type, or a plain gap.
pub fn bay_walls(
    rect: TileRect,
    wall: WallId,
    open: &[Side],
    door: Option<Doorway>,
) -> Vec<BuildCommand> {
    bay_walls_with(rect, wall, Some(WallId::DOORWAY), open, door)
}

/// As [`bay_walls`], with doorways of type `doorway` at `door`, or a gap
/// with no wall there when `doorway` is `None`.
pub fn bay_walls_with(
    rect: TileRect,
    wall: WallId,
    doorway: Option<WallId>,
    open: &[Side],
    door: Option<Doorway>,
) -> Vec<BuildCommand> {
    let mut commands = Vec::new();
    for side in Side::ALL {
        if open.contains(&side) {
            continue;
        }
        let run = side.run_of(rect);
        let mut pieces = vec![(0u16, run.len, Some(wall))];
        if let Some(door) = door.filter(|door| door.side == side) {
            let start = door.offset.min(run.len);
            let end = door.offset.saturating_add(door.width).min(run.len);
            pieces = vec![
                (0, start, Some(wall)),
                (start, end, doorway),
                (end, run.len, Some(wall)),
            ];
        }
        for (from, to, kind) in pieces {
            let Some(kind) = kind.filter(|_| to > from) else {
                continue;
            };
            let start = match run.axis {
                EdgeAxis::X => Vertex::new(run.start.x + from as i32, run.start.z, run.start.level),
                EdgeAxis::Z => Vertex::new(run.start.x, run.start.z + from as i32, run.start.level),
            };
            commands.push(BuildCommand::PlaceWalls {
                run: WallRun {
                    start,
                    axis: run.axis,
                    len: to - from,
                },
                wall: kind,
            });
        }
    }
    commands
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect() -> TileRect {
        TileRect::from_corners(TilePos::new(2, 3, 1), TilePos::new(5, 4, 1))
    }

    #[test]
    fn sides_name_their_edges() {
        let rect = rect();
        for side in Side::ALL {
            let run = side.run_of(rect);
            let len = match side {
                Side::North | Side::South => rect.width(),
                Side::East | Side::West => rect.depth(),
            };
            assert_eq!(run.len as i32, len);
            for edge in run.edges() {
                let [a, b] = edge.tiles();
                // One side of each edge is in the rectangle, the other is out,
                // and the outside one is across `side`.
                let (inside, outside) = if rect.contains(a) { (a, b) } else { (b, a) };
                assert!(rect.contains(inside) && !rect.contains(outside), "{side:?}");
                assert_eq!(side.neighbour(inside), outside);
                assert_eq!(side.edge_of(inside), edge);
            }
        }
        assert_eq!(Side::North.opposite(), Side::South);
    }

    #[test]
    fn entrances_know_their_tiles() {
        for side in Side::ALL {
            let entrance = Entrance {
                run: side.run_of(rect()),
                side,
                kind: EntranceKind::Gap,
            };
            for (inside, outside) in entrance.inside_tiles().zip(entrance.outside_tiles()) {
                assert!(rect().contains(inside), "{side:?}");
                assert!(!rect().contains(outside), "{side:?}");
                assert_eq!(side.neighbour(inside), outside);
            }
        }
    }

    #[test]
    fn bay_walls_leave_sides_and_doors_open() {
        let rect = rect();
        let wall = WallId(1);
        let all = bay_walls(rect, wall, &[], None);
        assert_eq!(all.len(), 4);
        let edges = |commands: &[BuildCommand]| -> usize {
            commands
                .iter()
                .map(|c| match c {
                    BuildCommand::PlaceWalls { run, .. } => run.len as usize,
                    _ => 0,
                })
                .sum()
        };
        assert_eq!(edges(&all), 2 * (4 + 2));
        let open_front = bay_walls(rect, wall, &[Side::South], None);
        assert_eq!(open_front.len(), 3);
        assert_eq!(edges(&open_front), 4 + 2 + 2);
        let door = Doorway {
            side: Side::North,
            offset: 1,
            width: 2,
        };
        let with_door = bay_walls(rect, wall, &[], Some(door));
        assert_eq!(with_door.len(), 6, "the north side is wall, doorway, wall");
        assert_eq!(edges(&with_door), 12, "every edge has a wall or a doorway");
        let doorways: Vec<WallRun> = with_door
            .iter()
            .filter_map(|c| match c {
                BuildCommand::PlaceWalls { run, wall } if *wall == WallId::DOORWAY => Some(*run),
                _ => None,
            })
            .collect();
        assert_eq!(doorways.len(), 1);
        assert_eq!(doorways[0].start, Vertex::new(3, 3, 1));
        assert_eq!((doorways[0].axis, doorways[0].len), (EdgeAxis::X, 2));
        // A door at the very end leaves one piece of wall beside it.
        let end_door = Doorway {
            side: Side::East,
            offset: 0,
            width: 1,
        };
        assert_eq!(bay_walls(rect, wall, &[], Some(end_door)).len(), 5);
        // With no doorway type, a plain gap as before.
        let gap = bay_walls_with(rect, wall, None, &[], Some(door));
        assert_eq!(gap.len(), 5, "the north side is split in two");
        assert_eq!(edges(&gap), 12 - 2);
        assert!(gap.iter().all(|c| matches!(c, BuildCommand::PlaceWalls { wall: w, .. } if *w == wall)));
    }

    #[test]
    fn checklist_lines_read_well() {
        let missing = |have, need| RoomProblem::MissingObjects {
            tag: "table".into(),
            label: "table".into(),
            plural: "tables".into(),
            have,
            need,
        };
        assert_eq!(missing(0, 2).message(), "Missing two tables");
        assert_eq!(missing(1, 2).message(), "1 of 2 tables placed");
        let counter = RoomProblem::MissingObjects {
            tag: "counter".into(),
            label: "counter".into(),
            plural: "counters".into(),
            have: 0,
            need: 1,
        };
        assert_eq!(counter.message(), "Missing a counter");
        assert_eq!(
            RoomProblem::NeedsWall {
                side: Side::North,
                gaps: 3
            }
            .message(),
            "Needs a wall on the north side"
        );
        assert_eq!(RoomProblem::NoEntrance.message(), "Has no way in");
        assert_eq!(RoomProblem::Unreachable.message(), "Cannot be reached");
        let broken = |broken| RoomProblem::OutOfOrder {
            tag: "cooker".into(),
            name: "grill".into(),
            plural: "grills".into(),
            broken,
        };
        assert_eq!(broken(1).message(), "The grill is out of order");
        assert_eq!(broken(2).message(), "Two grills are out of order");
        assert_eq!(
            RoomProblem::NoStaff {
                role: "clerk".into(),
                have: 0,
                need: 1
            }
            .message(),
            "No clerk assigned"
        );
        assert_eq!(number_word(14), "14");
    }

    #[test]
    fn distance_to_an_entrance() {
        // A doorway on the east side of tile (12, 11): the line x = 13, z 11..12.
        let door = Entrance {
            run: WallRun {
                start: Vertex::new(13, 11, 0),
                axis: EdgeAxis::Z,
                len: 1,
            },
            side: Side::East,
            kind: EntranceKind::Doorway,
        };
        assert_eq!(door.distance_from(TilePos::new(12, 11, 0)), 0.5);
        assert_eq!(door.distance_from(TilePos::new(16, 11, 0)), 3.5);
        assert_eq!(door.distance_from(TilePos::new(13, 15, 0)), (0.25f32 + 12.25).sqrt());
        assert!((door.distance_from(TilePos::new(12, 11, 1)) - (0.25 + 9.0f32).sqrt()).abs() < 1e-6);
    }

    #[test]
    fn distance_to_a_rect() {
        let rect = TileRect::from_corners(TilePos::new(10, 10, 0), TilePos::new(12, 12, 0));
        assert_eq!(rect_distance(rect, TilePos::new(11, 11, 0)), 0.0);
        assert_eq!(rect_distance(rect, TilePos::new(15, 11, 0)), 2.5);
        assert!((rect_distance(rect, TilePos::new(11, 11, 1)) - LEVEL_HEIGHT).abs() < 1e-6);
    }
}

/// A patron has the restroom until they finish washing and exit.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RestroomOccupied;
