//! Construction commands and the replicated placed-object component.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::coords::{
    Edge, LEVEL_HEIGHT, Level, Rotation, TilePos, TileRect, WallRun, level_floor_y,
};
use crate::defs::{Footprint, ObjectLayer};
use crate::players::PlayerId;

/// A floor type: an index into `floors.ron`, starting at 1. 0 means no floor.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub struct FloorId(pub u8);

impl FloorId {
    pub const NONE: FloorId = FloorId(0);

    pub fn is_none(self) -> bool {
        self.0 == 0
    }
}

/// A wall type: an index into `walls.ron`, starting at 1. 0 means no wall.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub struct WallId(pub u8);

impl WallId {
    pub const NONE: WallId = WallId(0);

    /// The standard doorway: the fourth entry in `walls.ron`. Wall types are
    /// stored by position and only ever appended, so it never moves; the
    /// content loader checks that it is passable. Other passable types
    /// (`WallDef::passable`) are doorways too.
    pub const DOORWAY: WallId = WallId(4);

    pub fn is_none(self) -> bool {
        self.0 == 0
    }
}

/// A client's request to change the world. The server validates it and
/// applies it or answers with [`crate::feedback::CommandRejected`].
///
/// Registered as a replicon client message by the `build` crate.
#[derive(Message, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum BuildCommand {
    /// Lay `floor` on every tile of `rect`. Tiles that cannot take it are skipped.
    PlaceFloor { rect: TileRect, floor: FloorId },
    /// Remove the floor from every tile of `rect`. Tiles that must keep it are skipped.
    RemoveFloor { rect: TileRect },
    /// Build `wall` on every edge of `run`. Edges that cannot take it are skipped.
    PlaceWalls { run: WallRun, wall: WallId },
    /// Remove walls from every edge of `run`.
    RemoveWalls { run: WallRun },
    /// Place one object. `origin` is the minimum-corner tile of the rotated footprint.
    PlaceObject {
        def: String,
        origin: TilePos,
        rotation: Rotation,
    },
    /// Remove the object covering `tile`, preferring standing objects over ground ones.
    RemoveObject { tile: TilePos },
    /// Swap a built doorway with a wall or empty edge on this level.
    MoveDoor { from: Edge, to: Edge },
    MoveObject { source: PlacedObject, origin: TilePos, rotation: Rotation },
}

impl BuildCommand {
    /// The level the command acts on.
    pub fn level(&self) -> Level {
        match self {
            BuildCommand::PlaceFloor { rect, .. } | BuildCommand::RemoveFloor { rect } => {
                rect.level
            }
            BuildCommand::PlaceWalls { run, .. } | BuildCommand::RemoveWalls { run } => run.level(),
            BuildCommand::PlaceObject { origin, .. } | BuildCommand::MoveObject { origin, .. } => origin.level,
            BuildCommand::RemoveObject { tile } => tile.level,
            BuildCommand::MoveDoor { from, .. } => from.level,
        }
    }
}

/// Work the player has laid out and paid for, waiting for a technician to
/// carry it out. Spawned by the server with `Replicated` when construction
/// is staffed (`build::Construction::Staffed`); the `construction` crate
/// posts a build job for it once it can be done and applies it when the job
/// is finished.
///
/// Building rules treat the world as it will be once every blueprint is
/// done, so new work fits around planned work. A floor tile, a wall edge and
/// an object are one blueprint each.
///
/// Immutable, like [`PlacedObject`].
#[derive(Component, Serialize, Deserialize, Clone, Debug, PartialEq)]
#[component(immutable)]
pub struct Blueprint {
    pub work: BlueprintWork,
    /// Credits paid for it, all given back if it is called off before it is
    /// built. Taking things down is paid for (refunded) when ordered, and
    /// costs nothing here.
    pub cost: i64,
    /// Who laid it out, if a player did.
    pub owner: Option<PlayerId>,
}

/// What a [`Blueprint`] does once built.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum BlueprintWork {
    /// Lay `floor` on `tile`, or take the floor up when `floor` is none.
    Floor { tile: TilePos, floor: FloorId },
    /// Raise `wall` on `edge`, or take the wall down when `wall` is none.
    Wall { edge: Edge, wall: WallId },
    /// Put an object together. Stairs cut their stairwell, the `cut` tiles
    /// on the level above, as they are built.
    Object {
        object: PlacedObject,
        cut: Vec<TilePos>,
    },
    /// Take apart the object standing as `object` does.
    Demolish { object: PlacedObject },
    /// Both edges change together when the technician finishes.
    MoveDoor { from: Edge, to: Edge, door: WallId, replacement: WallId },
    MoveObject { source: PlacedObject, object: PlacedObject },
}

impl BlueprintWork {
    /// Equipment represented by a ghost at its planned destination.
    pub fn planned_object(&self) -> Option<&PlacedObject> {
        match self {
            Self::Object { object, .. } | Self::MoveObject { object, .. } => Some(object),
            _ => None,
        }
    }

    /// The level the work is on.
    pub fn level(&self) -> Level {
        match self {
            BlueprintWork::Floor { tile, .. } => tile.level,
            BlueprintWork::Wall { edge, .. } => edge.level,
            BlueprintWork::MoveDoor { from, .. } => from.level,
            BlueprintWork::Object { object, .. } | BlueprintWork::MoveObject { object, .. } | BlueprintWork::Demolish { object } => {
                object.origin.level
            }
        }
    }

    /// Whether the work takes something away rather than adding it.
    pub fn is_removal(&self) -> bool {
        match self {
            BlueprintWork::Floor { floor, .. } => floor.is_none(),
            BlueprintWork::Wall { wall, .. } => wall.is_none(),
            BlueprintWork::Object { .. } | BlueprintWork::MoveObject { .. } | BlueprintWork::MoveDoor { .. } => false,
            BlueprintWork::Demolish { .. } => true,
        }
    }
}

/// An object standing on the grid. Spawned by the server with `Replicated`.
///
/// Immutable: to change an object, remove it and place a new one. Replicon
/// then always replicates it as an insertion, and observers on `Insert` and
/// `Remove` see every change.
#[derive(Component, Serialize, Deserialize, Clone, Debug, PartialEq)]
#[component(immutable)]
pub struct PlacedObject {
    /// The object definition id in `objects.ron`.
    pub def: String,
    /// Minimum-corner tile of the rotated footprint.
    pub origin: TilePos,
    pub rotation: Rotation,
    /// Footprint after rotation: `w` along X, `d` along Z.
    pub size: Footprint,
    pub layer: ObjectLayer,
    /// Who placed it, if a player did.
    pub owner: Option<PlayerId>,
}

impl PlacedObject {
    pub fn new(def: &crate::defs::ObjectDef, origin: TilePos, rotation: Rotation, owner: Option<PlayerId>) -> Self {
        Self {
            def: def.id.clone(),
            origin,
            rotation,
            size: def.footprint().rotated(rotation),
            layer: def.layer,
            owner,
        }
    }

    /// Every tile under the object.
    pub fn tiles(&self) -> impl Iterator<Item = TilePos> + use<> {
        footprint_rect(self.origin, self.size).tiles()
    }

    /// World position of the footprint centre on the object's floor. Models
    /// have their origin here.
    pub fn center(&self) -> Vec3 {
        footprint_center(self.origin, self.size)
    }

    pub fn covers(&self, tile: TilePos) -> bool {
        footprint_rect(self.origin, self.size).contains(tile)
    }
}

/// The tiles covered by a footprint whose minimum corner is `origin`.
pub fn footprint_rect(origin: TilePos, size: Footprint) -> TileRect {
    TileRect {
        level: origin.level,
        min_x: origin.x,
        min_z: origin.z,
        max_x: origin.x + size.w.max(1) as i32 - 1,
        max_z: origin.z + size.d.max(1) as i32 - 1,
    }
}

/// World centre of a footprint whose minimum corner is `origin`.
pub fn footprint_center(origin: TilePos, size: Footprint) -> Vec3 {
    Vec3::new(
        origin.x as f32 + size.w as f32 * 0.5,
        crate::coords::level_floor_y(origin.level),
        origin.z as f32 + size.d as f32 * 0.5,
    )
}

/// The origin that centres a footprint on `tile`, as the placement tool does.
pub fn origin_centered_on(tile: TilePos, size: Footprint) -> TilePos {
    tile.offset(-((size.w as i32 - 1) / 2), -((size.d as i32 - 1) / 2))
}

/// The shape of a placed stairs object: which tiles it climbs over and where
/// walkers step on and off. Computed from the footprint alone, so server,
/// client and every crate agree.
///
/// The stairs stand on `level` and climb to `level + 1`. At rotation 0 the
/// front faces +Z: the low end is at the front, the high end at the back.
///
/// A flight is `width` columns side by side (standard stairs one, wide
/// stairs two). Each column climbs on its own: `front`, `entry` and
/// `landing` belong to column 0, the one at the lowest X or Z, and
/// [`StairsLayout::columns`] gives each column as a one-wide layout.
/// [`StairsLayout::tiles`] and [`StairsLayout::stairwell`] cover every column.
///
/// A walker crosses a column in a straight line from
/// [`StairsLayout::start`], the centre of its entry tile, to
/// [`StairsLayout::end`], the centre of its landing tile: flat for the first
/// half tile, rising linearly over the stair tiles, flat for the last half
/// tile. [`StairsLayout::height_at`] gives the height anywhere on the flight.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct StairsLayout {
    /// The level the stairs stand on.
    pub level: Level,
    /// The way the front faces, in tile steps. Walking up goes the other way.
    pub facing: IVec2,
    /// The stair tile at the low front end of column 0, on `level`.
    pub front: TilePos,
    /// Stair tiles from front to back: the length of the climb.
    pub run: u8,
    /// The tile in front of column 0's low end, on `level`, where walkers
    /// step on.
    pub entry: TilePos,
    /// The tile behind column 0's high end, on `level + 1`, where walkers
    /// step off.
    pub landing: TilePos,
    /// Columns side by side, each climbable on its own. 1 for standard stairs.
    #[serde(default = "one_u8")]
    pub width: u8,
}

fn one_u8() -> u8 {
    1
}

/// One long side of a flight of stairs, as seen from the front at rotation
/// 0 (facing +Z): `Left` is the model's −X side, `Right` its +X side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StairsSide {
    Left,
    Right,
}

impl StairsLayout {
    /// The layout of stairs with this footprint: as many columns as the
    /// footprint is wide across the climb.
    pub fn new(origin: TilePos, size: Footprint, rotation: Rotation) -> Self {
        let facing = rotation.facing();
        let rect = footprint_rect(origin, size);
        let (run, across) = if rotation.is_sideways() {
            (size.w.max(1), size.d.max(1))
        } else {
            (size.d.max(1), size.w.max(1))
        };
        let front = match rotation.turns() {
            0 => TilePos::new(rect.min_x, rect.max_z, origin.level),
            1 => TilePos::new(rect.max_x, rect.min_z, origin.level),
            2 => TilePos::new(rect.min_x, rect.min_z, origin.level),
            _ => TilePos::new(rect.min_x, rect.min_z, origin.level),
        };
        let back = front.offset(-facing.x * (run as i32 - 1), -facing.y * (run as i32 - 1));
        Self {
            level: origin.level,
            facing,
            front,
            run,
            entry: front.offset(facing.x, facing.y),
            landing: back
                .offset(-facing.x, -facing.y)
                .with_level(origin.level.saturating_add(1)),
            width: across,
        }
    }

    /// The layout of a placed object, assuming it is stairs.
    pub fn of(object: &PlacedObject) -> Self {
        Self::new(object.origin, object.size, object.rotation)
    }

    /// The level the stairs lead to.
    pub fn top_level(&self) -> Level {
        self.landing.level
    }

    /// One tile step from a column to the next: +X for stairs facing along
    /// Z, +Z for stairs facing along X.
    pub fn across(&self) -> IVec2 {
        IVec2::new(self.facing.y.abs(), self.facing.x.abs())
    }

    /// Column `k` of the flight as a one-wide layout. Column 0 is `self`
    /// narrowed to one column.
    pub fn column(&self, k: u8) -> StairsLayout {
        let step = self.across() * k as i32;
        Self {
            front: self.front.offset(step.x, step.y),
            entry: self.entry.offset(step.x, step.y),
            landing: self.landing.offset(step.x, step.y),
            width: 1,
            ..*self
        }
    }

    /// Every column as a one-wide layout, column 0 first.
    pub fn columns(&self) -> impl Iterator<Item = StairsLayout> + use<> {
        let layout = *self;
        (0..layout.width.max(1)).map(move |k| layout.column(k))
    }

    /// The stair tile at the high back end of column 0, on `level`.
    pub fn back(&self) -> TilePos {
        let n = self.run as i32 - 1;
        self.front.offset(-self.facing.x * n, -self.facing.y * n)
    }

    /// The stair tiles walked over, on `level`: column by column, each from
    /// the low front to the high back.
    pub fn tiles(&self) -> impl Iterator<Item = TilePos> + use<> {
        let Self {
            front, facing, run, ..
        } = *self;
        let across = self.across();
        (0..self.width.max(1) as i32).flat_map(move |k| {
            let column = front.offset(across.x * k, across.y * k);
            (0..run as i32).map(move |i| column.offset(-facing.x * i, -facing.y * i))
        })
    }

    /// The tiles on `level + 1` above the climb, every column. They must
    /// stay open, with no floor, while the stairs stand.
    pub fn stairwell(&self) -> impl Iterator<Item = TilePos> + use<> {
        let level = self.top_level();
        self.tiles().map(move |tile| tile.with_level(level))
    }

    /// Every column's entry tile, column 0 first.
    pub fn entries(&self) -> impl Iterator<Item = TilePos> + use<> {
        self.columns().map(|c| c.entry)
    }

    /// Every column's landing tile, column 0 first.
    pub fn landings(&self) -> impl Iterator<Item = TilePos> + use<> {
        self.columns().map(|c| c.landing)
    }

    /// The edge between column 0's entry tile and its front stair tile, on
    /// `level`.
    pub fn front_edge(&self) -> Edge {
        edge_between(self.front, self.entry)
    }

    /// The edge between column 0's landing and the tile above its back stair
    /// tile, on `level + 1`.
    pub fn back_edge(&self) -> Edge {
        edge_between(self.back().with_level(self.top_level()), self.landing)
    }

    /// Every column's front edge, on `level`, column 0 first.
    pub fn front_edges(&self) -> impl Iterator<Item = Edge> + use<> {
        self.columns().map(|c| c.front_edge())
    }

    /// Every column's back edge, on `level + 1`, column 0 first.
    pub fn back_edges(&self) -> impl Iterator<Item = Edge> + use<> {
        self.columns().map(|c| c.back_edge())
    }

    /// The edges along one long side of the flight, front to back: beside
    /// the stair tiles on `level`, then beside the stairwell on `level + 1`.
    ///
    /// Walls straddle their grid line, so a wall on one of these edges
    /// reaches 0.1 m over the flight, where the stair model has its own side
    /// panel. Such a wall replaces that panel: the client should leave the
    /// panel out on that side and let the wall's face be the side of the
    /// flight (the treads run under the wall's half). The build rules let a
    /// wall stand there; the walk up stays clear of it, since walkers keep to
    /// the middle of each column.
    pub fn side_edges(&self, side: StairsSide) -> impl Iterator<Item = Edge> + use<> {
        let out = self.side_step(side);
        // The outermost column on that side.
        let k = if out.dot(self.across()) < 0 {
            0
        } else {
            self.width.max(1) - 1
        };
        let column = self.column(k);
        column
            .tiles()
            .chain(column.stairwell())
            .map(move |tile| edge_between(tile, tile.offset(out.x, out.y)))
    }

    /// One tile step out of the flight on `side`. The model's −X axis turns
    /// with it: −X at rotation 0, then +Z, +X, −Z.
    pub fn side_step(&self, side: StairsSide) -> IVec2 {
        let left = IVec2::new(-self.facing.y, self.facing.x);
        match side {
            StairsSide::Left => left,
            StairsSide::Right => -left,
        }
    }

    /// Which long side of the flight `edge` runs along, if any (see
    /// [`StairsLayout::side_edges`]).
    pub fn side_of(&self, edge: Edge) -> Option<StairsSide> {
        [StairsSide::Left, StairsSide::Right]
            .into_iter()
            .find(|&side| self.side_edges(side).any(|e| e == edge))
    }

    /// Horizontal walking distance from `start` to `end`, in metres.
    pub fn horizontal_length(&self) -> f32 {
        self.run as f32 + 1.0
    }

    /// Walking distance from `start` to `end` along the surface, in metres:
    /// half a tile flat, the slope, half a tile flat.
    pub fn walk_length(&self) -> f32 {
        1.0 + (self.run as f32).hypot(LEVEL_HEIGHT)
    }

    /// Where a walker steps on: the centre of the entry tile, on its floor.
    pub fn start(&self) -> Vec3 {
        self.entry.center()
    }

    /// Where a walker steps off: the centre of the landing tile, on its floor.
    pub fn end(&self) -> Vec3 {
        self.landing.center()
    }

    /// Height of the walking surface at `point`, measured along the climb
    /// from the entry centre. Flat for half a tile at each end, rising
    /// linearly between. Points beyond either end get that end's height.
    pub fn height_at(&self, point: Vec3) -> f32 {
        let start = self.start();
        let up = Vec2::new(-self.facing.x as f32, -self.facing.y as f32);
        let along = Vec2::new(point.x - start.x, point.z - start.z).dot(up);
        let rise = ((along - 0.5) / self.run as f32).clamp(0.0, 1.0);
        level_floor_y(self.level) + rise * LEVEL_HEIGHT
    }
}

/// The edge between two orthogonally neighbouring tiles on one level.
fn edge_between(a: TilePos, b: TilePos) -> Edge {
    match (b.x - a.x, b.z - a.z) {
        (1, _) => a.east_edge(),
        (-1, _) => a.west_edge(),
        (_, 1) => a.south_edge(),
        _ => a.north_edge(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(turns: u8) -> StairsLayout {
        let rotation = Rotation::quarter_turns(turns);
        StairsLayout::new(
            TilePos::new(10, 20, 1),
            Footprint::new(1, 4).rotated(rotation),
            rotation,
        )
    }

    #[test]
    fn stairs_layout_at_each_rotation() {
        // Rotation 0: footprint (10, 20..=23), front faces +Z.
        let s = layout(0);
        assert_eq!(s.front, TilePos::new(10, 23, 1));
        assert_eq!(s.back(), TilePos::new(10, 20, 1));
        assert_eq!(s.entry, TilePos::new(10, 24, 1));
        assert_eq!(s.landing, TilePos::new(10, 19, 2));
        assert_eq!(s.front_edge(), TilePos::new(10, 24, 1).north_edge());
        assert_eq!(s.back_edge(), TilePos::new(10, 20, 2).north_edge());
        // Rotation 1: footprint (10..=13, 20), front faces +X.
        let s = layout(1);
        assert_eq!(
            (s.front, s.back()),
            (TilePos::new(13, 20, 1), TilePos::new(10, 20, 1))
        );
        assert_eq!(s.entry, TilePos::new(14, 20, 1));
        assert_eq!(s.landing, TilePos::new(9, 20, 2));
        assert_eq!(s.front_edge(), TilePos::new(14, 20, 1).west_edge());
        assert_eq!(s.back_edge(), TilePos::new(10, 20, 2).west_edge());
        // Rotation 2: front faces -Z.
        let s = layout(2);
        assert_eq!(
            (s.front, s.back()),
            (TilePos::new(10, 20, 1), TilePos::new(10, 23, 1))
        );
        assert_eq!(s.entry, TilePos::new(10, 19, 1));
        assert_eq!(s.landing, TilePos::new(10, 24, 2));
        // Rotation 3: front faces -X.
        let s = layout(3);
        assert_eq!(
            (s.front, s.back()),
            (TilePos::new(10, 20, 1), TilePos::new(13, 20, 1))
        );
        assert_eq!(s.entry, TilePos::new(9, 20, 1));
        assert_eq!(s.landing, TilePos::new(14, 20, 2));
        for turns in 0..4 {
            let s = layout(turns);
            let tiles: Vec<TilePos> = s.tiles().collect();
            assert_eq!(tiles.len(), 4);
            assert_eq!((tiles[0], tiles[3]), (s.front, s.back()));
            let object_rect = footprint_rect(
                TilePos::new(10, 20, 1),
                Footprint::new(1, 4).rotated(Rotation::quarter_turns(turns)),
            );
            assert!(tiles.iter().all(|t| object_rect.contains(*t)));
            assert!(!object_rect.contains(s.entry));
            assert!(s.stairwell().all(|t| t.level == 2));
            // The entry and landing are five tiles apart, straight along the climb.
            let d = s.end() - s.start();
            assert_eq!((d.x.abs() + d.z.abs(), d.y), (5.0, LEVEL_HEIGHT));
        }
    }

    #[test]
    fn wide_stairs_climb_in_two_columns() {
        for turns in 0..4 {
            let rotation = Rotation::quarter_turns(turns);
            let origin = TilePos::new(10, 20, 0);
            let size = Footprint::new(2, 4).rotated(rotation);
            let s = StairsLayout::new(origin, size, rotation);
            assert_eq!((s.width, s.run), (2, 4));
            // Column 0 is where standard stairs at the same origin climb.
            let narrow = StairsLayout::new(origin, Footprint::new(1, 4).rotated(rotation), rotation);
            assert_eq!(s.column(0), narrow, "turns {turns}");
            assert_eq!(narrow.width, 1);
            assert_eq!(narrow.columns().collect::<Vec<_>>(), [narrow]);
            let rect = footprint_rect(origin, size);
            let tiles: Vec<TilePos> = s.tiles().collect();
            assert_eq!(tiles.len(), 8);
            assert!(rect.tiles().all(|t| tiles.contains(&t)));
            assert_eq!(s.stairwell().count(), 8);
            let one = s.column(1);
            let step = s.across();
            assert_eq!(step.x.abs() + step.y.abs(), 1);
            assert_eq!(step.dot(s.facing), 0, "across the climb");
            assert_eq!(one.front, s.front.offset(step.x, step.y));
            assert_eq!(s.entries().collect::<Vec<_>>(), [s.entry, one.entry]);
            assert_eq!(s.landings().collect::<Vec<_>>(), [s.landing, one.landing]);
            for column in s.columns() {
                assert!(!rect.contains(column.entry));
                assert_eq!(column.landing.level, 1);
                assert!(rect.contains(column.front) && rect.contains(column.back()));
            }
            // The surface is level across the flight.
            let mid = |c: &StairsLayout| (c.start() + c.end()) * 0.5;
            assert!((s.height_at(mid(&one)) - 1.5).abs() < 1e-5);
            assert_eq!(s.height_at(one.start()), s.height_at(s.start()));
            // Each long side: four edges beside the flight, four beside the
            // stairwell above, all on the footprint's boundary.
            let left: Vec<Edge> = s.side_edges(StairsSide::Left).collect();
            let right: Vec<Edge> = s.side_edges(StairsSide::Right).collect();
            for edges in [&left, &right] {
                assert_eq!(edges.len(), 8);
                for (i, edge) in edges.iter().enumerate() {
                    assert_eq!(edge.level, if i < 4 { 0 } else { 1 });
                    let [a, b] = edge.tiles();
                    let flat = |t: TilePos| rect.contains(t.with_level(0));
                    assert!(flat(a) != flat(b), "turns {turns}: {edge:?}");
                }
            }
            assert!(left.iter().all(|e| !right.contains(e)));
            assert_eq!(s.side_of(left[2]), Some(StairsSide::Left));
            assert_eq!(s.side_of(right[5]), Some(StairsSide::Right));
            assert_eq!(s.side_of(s.front_edge()), None);
        }
        // At rotation 0 the model's left is its -X side.
        let s = StairsLayout::new(TilePos::new(10, 20, 0), Footprint::new(2, 4), Rotation::default());
        assert_eq!(s.side_edges(StairsSide::Left).next(), Some(TilePos::new(10, 23, 0).west_edge()));
        assert_eq!(s.side_edges(StairsSide::Right).next(), Some(TilePos::new(11, 23, 0).east_edge()));
        // Turned half round, its left is +X.
        let r = Rotation::quarter_turns(2);
        let s = StairsLayout::new(TilePos::new(10, 20, 0), Footprint::new(2, 4), r);
        assert_eq!(s.side_edges(StairsSide::Left).next(), Some(TilePos::new(11, 20, 0).east_edge()));
    }

    #[test]
    fn stairs_height_profile() {
        let s = layout(1);
        let base = level_floor_y(1);
        let at = |metres: f32| {
            let start = s.start();
            s.height_at(start + Vec3::new(-metres, 0.0, 0.0)) - base
        };
        assert_eq!(at(0.0), 0.0);
        assert_eq!(at(0.5), 0.0, "flat for half a tile");
        assert!((at(2.5) - 1.5).abs() < 1e-5, "half way up");
        assert!((at(4.5) - LEVEL_HEIGHT).abs() < 1e-5);
        assert!((at(5.0) - LEVEL_HEIGHT).abs() < 1e-5, "flat on the landing");
        assert_eq!(at(-2.0), 0.0);
        assert!((s.height_at(s.end()) - level_floor_y(2)).abs() < 1e-5);
        assert!((s.walk_length() - 6.0).abs() < 1e-5);
    }
}

/// Player-controlled ordering among pending construction jobs.
#[derive(Component, Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildOrder(pub i64);

/// Identify equipment by its complete placement so stale clicks are harmless.
#[derive(Message, Clone, Debug, Serialize, Deserialize)]
pub struct ReorderBuild {
    pub object: PlacedObject,
    pub first: bool,
}
