use std::collections::HashMap;
use std::sync::Arc;

use super::*;
use crate::map::octile;
use protocol::build::{FloorId, StairsLayout, WallId};
use protocol::coords::{ChunkKey, Edge, EdgeAxis, Level, Rotation, TileRect, Vertex, WallRun};
use protocol::defs::{FloorDef, MapDef, ObjectDef, WallDef};

fn object(id: &str, footprint: (u8, u8), blocks: bool, layer: &str) -> ObjectDef {
    // Parsed from RON, so fields added later with defaults need no change here.
    ron::from_str(&format!(
        "(id: {id:?}, name: {id:?}, category: props, footprint: {footprint:?}, \
         blocks_movement: {blocks}, cost: 0, layer: {layer})"
    ))
    .expect("object definition")
}

pub(crate) fn data() -> GameData {
    GameData {
        objects: vec![
            object("cabinet", (1, 1), true, "standard"),
            object("counter", (2, 1), true, "standard"),
            object("tank", (3, 2), true, "standard"),
            object("pad", (4, 4), false, "ground"),
            object("rug", (2, 2), false, "ground"),
            ron::from_str(
                "(id: \"stairs\", name: \"Stairs\", category: structures, \
                 footprint: (1, 4), cost: 0, kind: stairs)",
            )
            .expect("stairs definition"),
            ron::from_str(
                "(id: \"stairs_wide\", name: \"Wide Stairs\", category: structures, \
                 footprint: (2, 4), cost: 0, kind: stairs)",
            )
            .expect("wide stairs definition"),
        ],
        floors: vec![
            FloorDef {
                id: "concrete".into(),
                name: "Concrete".into(),
                color: (0, 0, 0),
                cost: 0,
            },
            FloorDef {
                id: "tile".into(),
                name: "Tile".into(),
                color: (0, 0, 0),
                cost: 0,
            },
        ],
        walls: vec![
            WallDef {
                id: "panel".into(),
                name: "Panel".into(),
                color: (0, 0, 0),
                cost: 0,
                passable: false,
                model: None,
                hatch_panel: None,
            },
            WallDef {
                id: "doorway".into(),
                name: "Doorway".into(),
                color: (0, 0, 0),
                cost: 0,
                passable: true,
                model: Some("door_frame".into()),
                hatch_panel: None,
            },
        ],
        maps: vec![MapDef {
            id: "test".into(),
            name: "Test".into(),
            size: (64, 64),
            levels: 2,
            start_focus: (0.0, 0.0),
        }],
        ..Default::default()
    }
}

/// The sources of a map and the map, updated by hand the way the plugin does.
struct Fixture {
    site: Site,
    grid: Grid,
    objects: ObjectIndex,
    data: GameData,
    nav: NavGrid,
    changes: NavChanges,
    blockers: NavBlockers,
    next_entity: u32,
}

/// The fixture's doorway type.
const DOOR: WallId = WallId(2);

fn t(x: i32, z: i32) -> TilePos {
    TilePos::new(x, z, 0)
}

impl Fixture {
    fn new(w: u32, d: u32, levels: Level) -> Self {
        let mut data = data();
        data.maps[0].size = (w, d);
        data.maps[0].levels = levels;
        let site = Site::from_map(&data.maps[0]);
        let mut f = Self {
            site,
            grid: Grid::default(),
            objects: ObjectIndex::default(),
            data,
            nav: NavGrid::default(),
            changes: NavChanges::default(),
            blockers: NavBlockers::default(),
            next_entity: 1,
        };
        f.rebuild();
        f
    }

    fn src(&self) -> NavSources<'_> {
        NavSources {
            site: &self.site,
            grid: &self.grid,
            objects: &self.objects,
            data: &self.data,
        }
    }

    fn rebuild(&mut self) {
        let src = NavSources {
            site: &self.site,
            grid: &self.grid,
            objects: &self.objects,
            data: &self.data,
        };
        self.nav.rebuild(&src);
        self.changes.clear();
    }

    /// Applies the recorded changes. Returns whether walkability changed.
    fn sync(&mut self) -> bool {
        self.blockers.take_changes(&mut self.changes);
        let src = NavSources {
            site: &self.site,
            grid: &self.grid,
            objects: &self.objects,
            data: &self.data,
        };
        let changed = self.nav.update(&src, &self.changes);
        self.changes.clear();
        changed
    }

    fn set_wall(&mut self, edge: Edge, wall: WallId) {
        if self.grid.set_wall(edge, wall) {
            self.changes.chunk(edge.owner_tile().chunk());
        }
    }

    fn wall(&mut self, edge: Edge) {
        self.set_wall(edge, WallId(1));
    }

    fn unwall(&mut self, edge: Edge) {
        self.set_wall(edge, WallId::NONE);
    }

    /// A doorway on `edge`, the fixture's second wall type.
    fn door(&mut self, edge: Edge) {
        self.set_wall(edge, DOOR);
    }

    fn wall_run(&mut self, a: (i32, i32), b: (i32, i32), level: Level) {
        let run = WallRun::between(Vertex::new(a.0, a.1, level), Vertex::new(b.0, b.1, level));
        for edge in run.edges() {
            self.wall(edge);
        }
    }

    fn floor(&mut self, rect: TileRect, floor: FloorId) {
        for tile in rect.tiles() {
            if self.grid.set_floor(tile, floor) {
                self.changes.chunk(tile.chunk());
            }
        }
    }

    fn place(&mut self, def: &str, x: i32, z: i32, level: Level, turns: u8) -> Entity {
        let def = self.data.object(def).unwrap();
        let rotation = Rotation::quarter_turns(turns);
        let object = PlacedObject {
            def: def.id.clone(),
            origin: TilePos::new(x, z, level),
            rotation,
            size: def.footprint().rotated(rotation),
            layer: def.layer,
            owner: None,
        };
        let entity = Entity::from_raw_u32(self.next_entity).unwrap();
        self.next_entity += 1;
        self.changes
            .tiles(footprint_rect(object.origin, object.size));
        self.objects.insert(entity, object);
        entity
    }

    fn remove(&mut self, entity: Entity) {
        let object = self.objects.get(entity).unwrap().clone();
        self.changes
            .tiles(footprint_rect(object.origin, object.size));
        self.objects.remove(entity);
    }

    fn cost(&self, from: TilePos, to: TilePos) -> Option<u32> {
        let path = self.nav.find_path(from, to)?;
        check_path(&self.nav, &path, from, to);
        self.nav.path_cost(&path)
    }
}

/// Every step of a route is legal and it joins the two ends.
fn check_path(nav: &NavGrid, path: &NavPath, from: TilePos, to: TilePos) {
    assert_eq!(path.start(), Some(from));
    assert_eq!(path.end(), Some(to));
    for pair in path.tiles.windows(2) {
        assert!(nav.can_step(pair[0], pair[1]), "illegal step {pair:?}");
    }
}

/// Tiny deterministic generator, so tests need no extra dependency.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: i32) -> i32 {
        (self.next() % n.max(1) as u64) as i32
    }
}

/// A map with random wall runs and objects.
fn scattered(seed: u64, w: u32, d: u32, walls: usize, objects: usize) -> Fixture {
    scattered_on(seed, w, d, 1, walls, objects)
}

/// The same with more levels, scattered on the ground only.
fn scattered_on(seed: u64, w: u32, d: u32, levels: Level, walls: usize, objects: usize) -> Fixture {
    let mut f = Fixture::new(w, d, levels);
    let mut rng = Rng(seed);
    let (w, d) = (w as i32, d as i32);
    for _ in 0..walls {
        let (x, z) = (1 + rng.below(w - 2), 1 + rng.below(d - 2));
        let len = 1 + rng.below(8);
        let b = if rng.below(2) == 0 {
            ((x + len).min(w - 1), z)
        } else {
            (x, (z + len).min(d - 1))
        };
        f.wall_run((x, z), b, 0);
    }
    let defs = ["cabinet", "counter", "tank", "pad"];
    for _ in 0..objects {
        let def = defs[rng.below(defs.len() as i32) as usize];
        let (x, z) = (rng.below(w - 3), rng.below(d - 3));
        let turns = rng.below(4) as u8;
        f.place(def, x, z, 0, turns);
    }
    f.rebuild();
    f
}

#[test]
fn ground_is_open_and_upper_levels_need_floor() {
    let mut f = Fixture::new(16, 16, 2);
    assert!(f.nav.is_ready());
    assert!(f.nav.is_walkable(t(0, 0)), "no floor needed on the ground");
    assert!(f.nav.is_walkable(t(15, 15)));
    assert!(!f.nav.is_walkable(t(16, 0)), "outside the site");
    assert!(!f.nav.is_walkable(t(-1, 3)));
    let up = TilePos::new(4, 4, 1);
    assert!(!f.nav.is_walkable(up), "no floor upstairs");
    assert!(!f.nav.is_walkable(TilePos::new(4, 4, 2)), "no such level");

    f.floor(TileRect::from_corners(up, up.offset(2, 0)), FloorId(1));
    assert!(f.sync());
    assert!(f.nav.is_walkable(up));
    assert!(f.nav.can_step(up, up.offset(1, 0)));
    assert!(!f.nav.can_step(up, up.offset(0, 1)), "no floor south of it");
    assert!(f.nav.find_path(up, up.offset(2, 0)).is_some());
    assert!(
        f.nav.find_path(up, t(4, 4)).is_none(),
        "levels are not linked"
    );

    // Floor on the ground changes nothing.
    f.floor(TileRect::single(t(2, 2)), FloorId(1));
    assert!(!f.sync());
}

#[test]
fn walls_block_steps_across_each_edge() {
    let centre = t(5, 5);
    let cases = [
        (centre.north_edge(), (0, -1)),
        (centre.east_edge(), (1, 0)),
        (centre.south_edge(), (0, 1)),
        (centre.west_edge(), (-1, 0)),
    ];
    for (edge, (dx, dz)) in cases {
        let mut f = Fixture::new(12, 12, 1);
        f.wall(edge);
        f.sync();
        let other = centre.offset(dx, dz);
        assert!(
            !f.nav.can_step(centre, other),
            "{edge:?} blocks the step out"
        );
        assert!(
            !f.nav.can_step(other, centre),
            "{edge:?} blocks the step in"
        );
        for (ox, oz) in [(0, -1), (1, 0), (0, 1), (-1, 0)] {
            if (ox, oz) != (dx, dz) {
                assert!(f.nav.can_step(centre, centre.offset(ox, oz)));
            }
        }
        assert!(f.nav.is_walkable(centre) && f.nav.is_walkable(other));
        // Walked around: no diagonal may pass either end of the wall.
        assert_eq!(f.cost(centre, other), Some(3 * STEP_COST));
    }
}

/// The tile a diagonal passes beside on its X side and on its Z side, and
/// the grid corner it passes through.
fn diagonal_parts(from: TilePos, dx: i32, dz: i32) -> (TilePos, TilePos, Vertex) {
    let corner = Vertex::new(from.x + (dx > 0) as i32, from.z + (dz > 0) as i32, 0);
    (from.offset(dx, 0), from.offset(0, dz), corner)
}

#[test]
fn diagonals_never_cut_corners() {
    let from = t(5, 5);
    for (dx, dz) in [(1, -1), (1, 1), (-1, 1), (-1, -1)] {
        let to = from.offset(dx, dz);
        let (side_x, side_z, corner) = diagonal_parts(from, dx, dz);

        let open = Fixture::new(12, 12, 1);
        assert!(open.nav.can_step(from, to), "open diagonal {dx},{dz}");

        // Any wall touching the corner the diagonal passes through blocks it,
        // including a wall run that merely ends there.
        for edge in corner.edges() {
            let mut f = Fixture::new(12, 12, 1);
            f.wall(edge);
            f.sync();
            assert!(!f.nav.can_step(from, to), "{dx},{dz} past {edge:?}");
            assert!(!f.nav.can_step(to, from), "{dx},{dz} back past {edge:?}");
        }
        let mut f = Fixture::new(12, 12, 1);
        let end = Vertex::new(corner.x, corner.z + 4 * dz, 0);
        f.wall_run((corner.x, corner.z), (end.x, end.z), 0);
        f.sync();
        assert!(!f.nav.can_step(from, to), "{dx},{dz} around a wall end");
        // The parallel diagonal one tile further from the wall end is fine.
        let beyond = from.offset(0, -dz);
        assert!(
            f.nav.can_step(beyond, beyond.offset(dx, dz)),
            "{dx},{dz} clear of the wall end"
        );

        // A blocking object on either side blocks it too.
        for side in [side_x, side_z] {
            let mut f = Fixture::new(12, 12, 1);
            f.place("cabinet", side.x, side.z, 0, 0);
            f.sync();
            assert!(!f.nav.can_step(from, to), "{dx},{dz} beside {side:?}");
            assert!(!f.nav.can_step(to, from));
            assert!(!f.nav.can_step(from, side));
        }
    }
}

#[test]
fn blocking_and_non_blocking_objects() {
    let mut f = Fixture::new(32, 32, 1);
    let pad = f.place("pad", 10, 10, 0, 0);
    assert!(!f.sync(), "a landing pad does not block");
    for tile in TileRect::from_corners(t(10, 10), t(13, 13)).tiles() {
        assert!(f.nav.is_walkable(tile));
    }
    let cabinet = f.place("cabinet", 11, 11, 0, 0);
    assert!(f.sync());
    assert!(!f.nav.is_walkable(t(11, 11)), "a cabinet on the pad blocks");
    assert!(f.nav.is_walkable(t(12, 11)));
    f.remove(pad);
    assert!(!f.sync(), "removing the pad changes nothing");
    assert!(!f.nav.is_walkable(t(11, 11)));
    f.remove(cabinet);
    assert!(f.sync());
    assert!(f.nav.is_walkable(t(11, 11)));
}

#[test]
fn rotated_footprints_block_their_tiles() {
    let mut f = Fixture::new(32, 32, 1);
    // A 3x2 tank turned a quarter covers 2 x 3 tiles.
    let tank = f.place("tank", 10, 10, 0, 1);
    f.sync();
    let blocked = TileRect::from_corners(t(10, 10), t(11, 12));
    for tile in TileRect::from_corners(t(8, 8), t(14, 14)).tiles() {
        assert_eq!(f.nav.is_walkable(tile), !blocked.contains(tile), "{tile:?}");
    }
    f.remove(tank);
    f.place("tank", 10, 10, 0, 2);
    f.sync();
    let blocked = TileRect::from_corners(t(10, 10), t(12, 11));
    for tile in TileRect::from_corners(t(8, 8), t(14, 14)).tiles() {
        assert_eq!(f.nav.is_walkable(tile), !blocked.contains(tile), "{tile:?}");
    }
    // Routes go around it.
    let path = f.nav.find_path(t(9, 10), t(13, 11)).unwrap();
    assert!(path.tiles.iter().all(|tile| !blocked.contains(*tile)));
}

#[test]
fn can_step_only_to_neighbours() {
    let f = Fixture::new(12, 12, 2);
    assert!(f.nav.can_step(t(5, 5), t(6, 6)));
    assert!(!f.nav.can_step(t(5, 5), t(5, 5)));
    assert!(!f.nav.can_step(t(5, 5), t(7, 5)));
    assert!(!f.nav.can_step(t(5, 5), TilePos::new(5, 5, 1)));
    assert!(!f.nav.can_step(t(0, 0), t(-1, 0)), "off the site");
}

#[test]
fn unreachable_goals_return_none_promptly() {
    let mut f = Fixture::new(256, 256, 2);
    // A closed room in the middle.
    f.wall_run((100, 100), (140, 100), 0);
    f.wall_run((100, 140), (140, 140), 0);
    f.wall_run((100, 100), (100, 140), 0);
    f.wall_run((140, 100), (140, 140), 0);
    assert!(f.sync());
    let outside = t(3, 3);
    let inside = t(120, 120);
    assert!(!f.nav.reachable(outside, inside));
    let before = search::searches();
    let started = std::time::Instant::now();
    assert!(f.nav.find_path(outside, inside).is_none());
    assert!(f.nav.find_path(inside, outside).is_none());
    assert!(
        f.nav
            .find_path_to_any(outside, &[inside, t(110, 130)])
            .is_none()
    );
    assert!(f.nav.find_path(outside, TilePos::new(3, 3, 1)).is_none());
    assert!(f.nav.find_path(outside, t(-5, 3)).is_none());
    assert_eq!(search::searches(), before, "answered without searching");
    assert!(started.elapsed() < std::time::Duration::from_millis(20));

    // A door makes it reachable.
    f.unwall(Edge::new(100, 120, 0, EdgeAxis::Z));
    assert!(f.sync());
    assert!(f.nav.reachable(outside, inside));
    assert!(f.cost(outside, inside).is_some());
}

#[test]
fn regions_split_and_join_across_chunk_borders() {
    let mut f = Fixture::new(96, 64, 1);
    // A wall along the chunk border x = 32 from top to bottom.
    f.wall_run((32, 0), (32, 64), 0);
    f.sync();
    assert!(!f.nav.reachable(t(31, 5), t(32, 5)));
    assert!(f.nav.reachable(t(31, 5), t(0, 63)));
    assert!(f.nav.reachable(t(32, 5), t(95, 63)));
    f.unwall(Edge::new(32, 40, 0, EdgeAxis::Z));
    f.sync();
    assert!(f.nav.reachable(t(31, 5), t(32, 5)));
    assert_eq!(f.cost(t(31, 40), t(32, 40)), Some(STEP_COST));
}

#[test]
fn find_path_is_straight_in_the_open() {
    let f = Fixture::new(64, 64, 1);
    assert_eq!(f.cost(t(2, 10), t(20, 10)), Some(18 * STEP_COST));
    assert_eq!(f.cost(t(2, 2), t(12, 12)), Some(10 * DIAGONAL_COST));
    assert_eq!(
        f.cost(t(0, 0), t(10, 3)),
        Some(7 * STEP_COST + 3 * DIAGONAL_COST)
    );
    let path = f.nav.find_path(t(4, 4), t(4, 4)).unwrap();
    assert_eq!(path.tiles, vec![t(4, 4)]);
}

#[test]
fn find_path_to_any_picks_the_cheapest_goal() {
    let mut f = Fixture::new(64, 64, 1);
    // `near` is close as the crow flies but behind a long wall.
    f.wall_run((12, 0), (12, 40), 0);
    f.sync();
    let from = t(10, 5);
    let near = t(14, 5);
    let far = t(10, 20);
    let boxed = t(60, 60);
    f.place("cabinet", 60, 60, 0, 0);
    f.sync();
    let (index, path) = f.nav.find_path_to_any(from, &[near, far, boxed]).unwrap();
    assert_eq!(index, 1);
    check_path(&f.nav, &path, from, far);
    assert_eq!(f.nav.path_cost(&path), f.cost(from, far));

    // Duplicates report the first index; standing on a goal costs nothing.
    let (index, _) = f.nav.find_path_to_any(from, &[far, near, far]).unwrap();
    assert_eq!(index, 0);
    let (index, path) = f.nav.find_path_to_any(from, &[near, from]).unwrap();
    assert_eq!((index, path.len()), (1, 1));
    assert!(f.nav.find_path_to_any(from, &[]).is_none());

    // Many goals: the same answer as trying each.
    let f = scattered(7, 64, 64, 120, 80);
    let mut rng = Rng(99);
    for _ in 0..20 {
        let from = t(rng.below(64), rng.below(64));
        let goals: Vec<TilePos> = (0..24).map(|_| t(rng.below(64), rng.below(64))).collect();
        let best = goals
            .iter()
            .filter_map(|&g| f.nav.find_path(from, g).and_then(|p| f.nav.path_cost(&p)))
            .min();
        let found = f.nav.find_path_to_any(from, &goals);
        assert_eq!(
            found.as_ref().and_then(|(_, p)| f.nav.path_cost(p)),
            best,
            "from {from:?}"
        );
        if let Some((index, path)) = found {
            assert_eq!(path.end(), Some(goals[index]));
        }
    }
}

#[test]
fn flow_fields_agree_with_find_path() {
    let f = scattered(3, 80, 70, 200, 120);
    let mut fields = FlowFields::default();
    let goal = f.nav.nearest_walkable(t(40, 35), 10).unwrap();
    let field = fields.get(&f.nav, goal);
    assert_eq!(field.goal(), goal);
    assert_eq!(field.distance(goal), Some(0));
    assert_eq!(field.next(goal), None);
    let mut rng = Rng(5);
    let mut compared = 0;
    for _ in 0..300 {
        let from = t(rng.below(80), rng.below(70));
        let expected = f
            .nav
            .find_path(from, goal)
            .and_then(|p| f.nav.path_cost(&p));
        assert_eq!(field.distance(from), expected, "from {from:?}");
        let Some(cost) = expected else {
            assert_eq!(field.next(from), None);
            continue;
        };
        compared += 1;
        let path = field.path_from(from).unwrap();
        check_path(&f.nav, &path, from, goal);
        assert_eq!(f.nav.path_cost(&path), expected);
        if let Some(next) = field.next(from) {
            let rest = field.distance(next).unwrap();
            assert_eq!(rest + f.nav.step_cost(from, next).unwrap(), cost);
        }
    }
    assert!(compared > 150, "most tiles reach the goal");

    // A field to the nearest of several goals.
    let goals = [t(5, 5), t(75, 65)];
    let any = fields.get_any(&f.nav, &goals);
    for _ in 0..50 {
        let from = t(rng.below(80), rng.below(70));
        let expected = f
            .nav
            .find_path_to_any(from, &goals)
            .and_then(|(_, p)| f.nav.path_cost(&p));
        assert_eq!(any.distance(from), expected);
    }
}

#[test]
fn flow_fields_are_shared_and_follow_the_revision() {
    let mut f = Fixture::new(48, 48, 1);
    let mut fields = FlowFields::default();
    let goal = t(40, 40);
    let a = fields.get(&f.nav, goal);
    let b = fields.get(&f.nav, goal);
    assert!(Arc::ptr_eq(&a, &b), "one field shared by every caller");
    assert_eq!(fields.computed(), 1);
    assert_eq!(a.distance(t(30, 40)), Some(10 * STEP_COST));
    assert!(fields.cached(&f.nav, goal).is_some());

    // A wall across the way changes the revision; the next request recomputes.
    f.wall_run((35, 30), (35, 48), 0);
    assert!(f.sync());
    assert!(!a.is_current(&f.nav));
    assert!(fields.cached(&f.nav, goal).is_none());
    let c = fields.get(&f.nav, goal);
    assert!(!Arc::ptr_eq(&a, &c), "a held field is copied, not changed");
    assert_eq!(a.distance(t(30, 40)), Some(10 * STEP_COST));
    assert_eq!((fields.computed(), fields.repaired()), (1, 1), "repaired");
    assert!(c.distance(t(30, 40)).unwrap() > 10 * STEP_COST);
    assert_same_field(&f.nav, &c, &[goal]);

    // Stale fields are dropped by prune; the cache is bounded.
    fields.get(&f.nav, t(1, 1));
    f.wall(Edge::new(2, 2, 0, EdgeAxis::X));
    f.sync();
    fields.prune(&f.nav);
    assert!(fields.is_empty());
    fields.set_capacity(2);
    for x in 0..5 {
        fields.get(&f.nav, t(x, 0));
    }
    assert_eq!(fields.len(), 2);

    // Unwalkable goals give an empty field.
    f.place("cabinet", 20, 20, 0, 0);
    f.sync();
    let empty = fields.get(&f.nav, t(20, 20));
    assert!(empty.is_empty());
    assert_eq!(empty.distance(t(0, 0)), None);
}

#[test]
fn revision_bumps_on_change_and_not_otherwise() {
    let mut f = Fixture::new(64, 64, 2);
    let start = f.nav.revision();
    assert!(start > 0, "built");

    assert!(!f.sync(), "nothing changed");
    assert_eq!(f.nav.revision(), start);

    f.wall(t(5, 5).north_edge());
    assert!(f.sync());
    assert_eq!(f.nav.revision(), start + 1);

    // Same wall again, a floor on the ground, a pad: no walkability change.
    f.wall(t(5, 5).north_edge());
    f.floor(TileRect::from_corners(t(0, 0), t(3, 3)), FloorId(1));
    f.place("pad", 20, 20, 0, 0);
    f.changes.chunk(ChunkKey::new(1, 1, 0));
    assert!(!f.sync());
    assert_eq!(f.nav.revision(), start + 1);

    // A different floor type upstairs is still floor.
    let upstairs = TileRect::from_corners(TilePos::new(0, 0, 1), TilePos::new(3, 3, 1));
    f.floor(upstairs, FloorId(1));
    assert!(f.sync());
    let after_floor = f.nav.revision();
    f.floor(upstairs, FloorId(2));
    assert!(!f.sync());
    assert_eq!(f.nav.revision(), after_floor);

    // Changes outside the site are ignored.
    f.changes.chunk(ChunkKey::new(10, 10, 0));
    f.changes.tiles(TileRect::single(t(-4, -4)));
    assert!(!f.sync());

    f.unwall(t(5, 5).north_edge());
    assert!(f.sync());
    assert_eq!(f.nav.revision(), after_floor + 1);
}

#[test]
fn incremental_updates_match_a_full_rebuild() {
    let mut f = Fixture::new(100, 70, 2);
    f.floor(
        TileRect::from_corners(TilePos::new(10, 10, 1), TilePos::new(60, 50, 1)),
        FloorId(1),
    );
    f.sync();
    let mut rng = Rng(11);
    let mut placed: Vec<Entity> = Vec::new();
    for step in 0..120 {
        let level = (rng.below(4) == 0) as Level;
        let (x, z) = (rng.below(100), rng.below(70));
        match rng.below(6) {
            0 | 1 => {
                let axis = if rng.below(2) == 0 {
                    EdgeAxis::X
                } else {
                    EdgeAxis::Z
                };
                let len = 1 + rng.below(6);
                let door = rng.below(3) == 0;
                for i in 0..len {
                    let edge = match axis {
                        EdgeAxis::X => Edge::new(x + i, z, level, axis),
                        EdgeAxis::Z => Edge::new(x, z + i, level, axis),
                    };
                    if door && i == len / 2 {
                        f.door(edge);
                    } else {
                        f.wall(edge);
                    }
                }
            }
            2 => f.unwall(Edge::new(x, z, level, EdgeAxis::X)),
            3 => {
                let defs = ["cabinet", "tank", "counter", "rug"];
                let def = defs[rng.below(4) as usize];
                placed.push(f.place(def, x, z, level, rng.below(4) as u8));
            }
            4 if !placed.is_empty() => {
                let e = placed.swap_remove(rng.below(placed.len() as i32) as usize);
                f.remove(e);
            }
            _ => {
                let rect = TileRect::from_corners(
                    TilePos::new(x, z, 1),
                    TilePos::new(x + rng.below(8), z + rng.below(8), 1),
                );
                let floor = if rng.below(3) == 0 {
                    FloorId::NONE
                } else {
                    FloorId(1)
                };
                f.floor(rect, floor);
            }
        }
        f.sync();
        let fresh = NavGrid::build(&f.src());
        assert_eq!(f.nav.flags, fresh.flags, "flags after step {step}");
        assert_eq!(f.nav.doors, fresh.doors, "doorways after step {step}");
        assert_eq!(f.nav.masks, fresh.masks, "masks after step {step}");
        assert_same_components(&f.nav, &fresh, step);
        assert_eq!(
            (0..f.nav.dims.tile_count())
                .map(|i| f.nav.reaches_outdoors(f.nav.dims.tile(i)))
                .collect::<Vec<_>>(),
            (0..fresh.dims.tile_count())
                .map(|i| fresh.reaches_outdoors(fresh.dims.tile(i)))
                .collect::<Vec<_>>(),
            "outdoors after step {step}"
        );
    }
}

/// Both maps split the walkable tiles into the same connected components.
fn assert_same_components(a: &NavGrid, b: &NavGrid, step: usize) {
    let mut a_to_b: HashMap<u32, u32> = HashMap::new();
    let mut b_to_a: HashMap<u32, u32> = HashMap::new();
    for i in 0..a.dims.tile_count() {
        let (ca, cb) = (a.component_of(i), b.component_of(i));
        assert_eq!(ca.is_some(), cb.is_some(), "tile {i} after step {step}");
        if let (Some(ca), Some(cb)) = (ca, cb) {
            assert_eq!(*a_to_b.entry(ca).or_insert(cb), cb, "after step {step}");
            assert_eq!(*b_to_a.entry(cb).or_insert(ca), ca, "after step {step}");
        }
    }
}

#[test]
fn steps_are_symmetric_and_components_match_routes() {
    let f = scattered(21, 70, 70, 300, 150);
    for z in 0..70 {
        for x in 0..70 {
            let a = t(x, z);
            for (dx, dz) in map::DIRS {
                let b = a.offset(dx, dz);
                assert_eq!(f.nav.can_step(a, b), f.nav.can_step(b, a), "{a:?} {b:?}");
            }
        }
    }
    let mut rng = Rng(8);
    for _ in 0..200 {
        let (a, b) = (
            t(rng.below(70), rng.below(70)),
            t(rng.below(70), rng.below(70)),
        );
        let field = FlowField::compute(&f.nav, &[b]);
        assert_eq!(f.nav.reachable(a, b), field.reaches(a), "{a:?} {b:?}");
        assert_eq!(f.nav.reachable(a, b), f.nav.find_path(a, b).is_some());
    }
}

#[test]
fn nearest_walkable_tile() {
    let mut f = Fixture::new(32, 32, 2);
    assert_eq!(f.nav.nearest_walkable(t(4, 4), 0), Some(t(4, 4)), "itself");
    f.place("tank", 10, 10, 0, 0); // covers 10..=12, 10..=11
    f.sync();
    assert_eq!(f.nav.nearest_walkable(t(11, 10), 3), Some(t(11, 9)));
    assert_eq!(f.nav.nearest_walkable(t(11, 11), 3), Some(t(11, 12)));
    assert_eq!(f.nav.nearest_walkable(t(11, 10), 0), None);
    // Straight-line distance, not square rings: (2, 0) beats (1, 2)...
    // and outside the site the search still finds the edge.
    assert_eq!(f.nav.nearest_walkable(t(-2, 5), 3), Some(t(0, 5)));
    let up = TilePos::new(5, 5, 1);
    assert_eq!(f.nav.nearest_walkable(up, 8), None, "no floor upstairs");
    f.floor(TileRect::single(TilePos::new(8, 9, 1)), FloorId(1));
    f.floor(TileRect::single(TilePos::new(9, 5, 1)), FloorId(1));
    f.sync();
    assert_eq!(f.nav.nearest_walkable(up, 8), Some(TilePos::new(9, 5, 1)));
    assert_eq!(f.nav.nearest_walkable(up, 3), None);
    assert_eq!(f.nav.nearest_walkable(TilePos::new(5, 5, 7), 8), None);
}

#[test]
fn links_join_levels() {
    let mut f = Fixture::new(40, 40, 2);
    let upstairs = TileRect::from_corners(TilePos::new(10, 10, 1), TilePos::new(20, 20, 1));
    f.floor(upstairs, FloorId(1));
    f.sync();
    let below = t(10, 10);
    let above = TilePos::new(10, 12, 1);
    let goal = TilePos::new(18, 18, 1);
    assert!(!f.nav.reachable(t(0, 0), goal));
    let revision = f.nav.revision();
    assert!(f.nav.add_link(below, above, 30));
    assert!(!f.nav.add_link(above, below, 30), "already linked");
    assert!(f.nav.revision() > revision);
    assert!(f.nav.reachable(t(0, 0), goal));
    assert!(f.nav.can_step(below, above) && f.nav.can_step(above, below));
    let path = f.nav.find_path(t(0, 0), goal).unwrap();
    check_path(&f.nav, &path, t(0, 0), goal);
    let i = path.tiles.iter().position(|&tile| tile == below).unwrap();
    assert_eq!(path.tiles[i + 1], above, "crosses at the link");
    let cost = f.nav.path_cost(&path).unwrap();
    assert_eq!(
        cost,
        10 * DIAGONAL_COST + 30 + 6 * DIAGONAL_COST + 2 * STEP_COST
    );
    let field = FlowField::compute(&f.nav, &[goal]);
    assert_eq!(field.distance(t(0, 0)), Some(cost));
    assert_eq!(field.next(below), Some(above));
    let waypoints = f.nav.waypoints(&path);
    assert!(waypoints.contains(&below) && waypoints.contains(&above));
    // Links survive incremental updates and need both ends walkable.
    f.place("cabinet", 10, 12, 1, 0);
    f.sync();
    assert!(!f.nav.reachable(t(0, 0), goal));
    let e = Entity::from_raw_u32(f.next_entity - 1).unwrap();
    f.remove(e);
    f.sync();
    assert!(f.nav.reachable(t(0, 0), goal));
    assert!(f.nav.remove_link(below, above));
    assert!(!f.nav.reachable(t(0, 0), goal));
}

#[test]
fn waypoints_straighten_open_runs() {
    let f = Fixture::new(64, 64, 1);
    let path = f.nav.find_path(t(2, 10), t(40, 10)).unwrap();
    assert_eq!(f.nav.waypoints(&path), vec![t(2, 10), t(40, 10)]);
    // A shallow slope is a staircase on the grid but one line to walk.
    let path = f.nav.find_path(t(0, 0), t(30, 7)).unwrap();
    assert_eq!(f.nav.waypoints(&path), vec![t(0, 0), t(30, 7)]);
    let short = NavPath {
        tiles: vec![t(1, 1), t(2, 2)],
    };
    assert_eq!(f.nav.waypoints(&short), short.tiles);
}

#[test]
fn waypoints_turn_at_wall_ends() {
    let mut f = Fixture::new(64, 64, 1);
    // A wall from (20, 0) to (20, 30): the route bends round its end.
    f.wall_run((20, 0), (20, 30), 0);
    f.sync();
    let path = f.nav.find_path(t(10, 5), t(30, 5)).unwrap();
    let points = f.nav.waypoints(&path);
    assert!(points.len() >= 3, "{points:?}");
    assert_eq!(points.first(), Some(&t(10, 5)));
    assert_eq!(points.last(), Some(&t(30, 5)));
    assert_segments_clear(&f, &points);
    assert!(!f.nav.clear_line(t(10, 5), t(30, 5)));
    // Passing the end of the wall needs room for the wall's thickness.
    assert!(!f.nav.clear_line(t(19, 29), t(21, 31)));
    assert!(f.nav.clear_line(t(19, 30), t(21, 30)));
}

#[test]
fn waypoints_never_cross_walls_or_blocked_tiles() {
    for seed in 1..6 {
        let f = scattered(seed, 72, 72, 260, 160);
        let mut rng = Rng(seed * 31 + 7);
        for _ in 0..60 {
            let a = t(rng.below(72), rng.below(72));
            let b = t(rng.below(72), rng.below(72));
            let Some(path) = f.nav.find_path(a, b) else {
                continue;
            };
            let points = f.nav.waypoints(&path);
            assert_eq!(points.first(), Some(&a));
            assert_eq!(points.last(), Some(&b));
            assert!(points.len() <= path.len());
            for p in &points {
                assert!(path.tiles.contains(p), "waypoints are route tiles");
            }
            assert_segments_clear(&f, &points);
        }
    }
}

/// Checks each segment by sampling, independently of `clear_line`: every
/// sample is on a walkable tile and no move between samples crosses a wall.
fn assert_segments_clear(f: &Fixture, points: &[TilePos]) {
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        assert!(f.nav.clear_line(a, b), "{a:?} -> {b:?}");
        let (ax, az) = (a.x as f64 + 0.5, a.z as f64 + 0.5);
        let (bx, bz) = (b.x as f64 + 0.5, b.z as f64 + 0.5);
        let samples = 200 * (1 + (a.x - b.x).abs().max((a.z - b.z).abs())) as usize;
        let mut prev = a;
        for s in 0..=samples {
            let k = s as f64 / samples as f64;
            let (x, z) = (ax + (bx - ax) * k, az + (bz - az) * k);
            let tile = TilePos::new(x.floor() as i32, z.floor() as i32, a.level);
            assert!(f.nav.is_walkable(tile), "{a:?} -> {b:?} crosses {tile:?}");
            if tile != prev {
                let (dx, dz) = (tile.x - prev.x, tile.z - prev.z);
                let (crossed, straight): (Vec<Edge>, bool) = match (dx, dz) {
                    (1, 0) => (vec![prev.east_edge()], true),
                    (-1, 0) => (vec![prev.west_edge()], true),
                    (0, 1) => (vec![prev.south_edge()], true),
                    (0, -1) => (vec![prev.north_edge()], true),
                    // Through a corner: every edge meeting there.
                    _ => (
                        Vertex::new(prev.x.max(tile.x), prev.z.max(tile.z), a.level)
                            .edges()
                            .to_vec(),
                        false,
                    ),
                };
                for edge in crossed {
                    // Straight through a doorway is fine; past its post is not.
                    let door = f.data.wall_passable(f.grid.wall(edge));
                    assert!(
                        !f.grid.has_wall(edge) || (door && straight),
                        "{a:?} -> {b:?} crosses the wall {edge:?}"
                    );
                }
                prev = tile;
            }
        }
    }
}

#[test]
fn stale_paths_are_detected() {
    let mut f = Fixture::new(32, 32, 1);
    let path = f.nav.find_path(t(2, 2), t(20, 2)).unwrap();
    assert_eq!(f.nav.path_cost(&path), Some(18 * STEP_COST));
    f.place("cabinet", 10, 2, 0, 0);
    f.sync();
    assert_eq!(f.nav.path_cost(&path), None, "a cabinet now stands on it");
    let steps: Vec<TilePos> = f.nav.steps(t(9, 2)).collect();
    assert!(!steps.contains(&t(10, 2)));
    assert_eq!(
        steps.len(),
        5,
        "8 minus the cabinet and both diagonals past it"
    );
}

fn key(n: u32) -> Entity {
    Entity::from_raw_u32(1000 + n).unwrap()
}

#[test]
fn blockers_set_replace_and_clear() {
    let mut f = Fixture::new(32, 32, 2);
    let hull = TileRect::from_corners(t(10, 10), t(13, 12));
    let start = f.nav.revision();
    f.blockers.set(key(1), hull.tiles().collect());
    assert!(f.sync());
    assert_eq!(f.nav.revision(), start + 1, "the revision bumps");
    for tile in TileRect::from_corners(t(8, 8), t(15, 14)).tiles() {
        assert_eq!(f.nav.is_walkable(tile), !hull.contains(tile), "{tile:?}");
    }
    assert!(!f.nav.can_step(t(9, 9), t(10, 10)), "no step onto the hull");
    // Routes go round it.
    let path = f.nav.find_path(t(9, 11), t(14, 11)).unwrap();
    assert!(path.tiles.iter().all(|tile| !hull.contains(*tile)));
    assert!(f.nav.path_cost(&path).unwrap() > 5 * STEP_COST);

    // The same set again changes nothing.
    let mut reversed: Vec<TilePos> = hull.tiles().collect();
    reversed.reverse();
    f.blockers.set(key(1), reversed);
    assert!(!f.blockers.has_changes());
    assert!(!f.sync());
    assert_eq!(f.nav.revision(), start + 1);

    // Replacing moves the blocked area.
    let moved = TileRect::from_corners(t(20, 20), t(21, 21));
    f.blockers.set(key(1), moved.tiles().collect());
    assert!(f.sync());
    assert!(f.nav.is_walkable(t(10, 10)), "the old set is gone");
    assert!(!f.nav.is_walkable(t(21, 21)));
    assert_eq!(f.blockers.get(key(1)).unwrap().len(), 4);

    // Two keys over one tile: it stays blocked until both clear.
    f.blockers.set(key(2), vec![t(21, 21), t(22, 21)]);
    f.sync();
    f.blockers.clear(key(1));
    assert!(f.sync());
    assert!(f.nav.is_walkable(t(20, 20)));
    assert!(
        !f.nav.is_walkable(t(21, 21)),
        "still held by the second key"
    );
    assert!(f.blockers.is_blocked(t(21, 21)));
    f.blockers.clear(key(2));
    f.blockers.clear(key(3)); // Never set: nothing happens.
    let before = f.nav.revision();
    assert!(f.sync());
    assert_eq!(f.nav.revision(), before + 1);
    assert!(f.nav.is_walkable(t(21, 21)) && f.nav.is_walkable(t(22, 21)));
    assert!(f.blockers.is_empty());

    // Blocking tiles that are not walkable anyway changes nothing.
    f.place("cabinet", 5, 5, 0, 0);
    f.sync();
    let before = f.nav.revision();
    f.blockers
        .set(key(4), vec![t(5, 5), TilePos::new(3, 3, 1), t(-2, 4)]);
    assert!(!f.sync());
    assert_eq!(f.nav.revision(), before);
    // ...but the tile stays blocked when the cabinet goes.
    let cabinet = Entity::from_raw_u32(f.next_entity - 1).unwrap();
    f.remove(cabinet);
    assert!(!f.sync());
    assert!(!f.nav.is_walkable(t(5, 5)));
}

#[test]
fn blockers_split_and_rejoin_regions() {
    let mut f = Fixture::new(96, 64, 1);
    // A wall along x = 40 with a three-tile gap at z = 30..33.
    f.wall_run((40, 0), (40, 30), 0);
    f.wall_run((40, 33), (40, 64), 0);
    f.sync();
    let (west, east) = (t(5, 5), t(90, 60));
    assert!(f.nav.reachable(west, east));
    // A hull parked in the gap closes it.
    let gap = TileRect::from_corners(t(38, 29), t(41, 33));
    f.blockers.set(key(1), gap.tiles().collect());
    assert!(f.sync());
    assert!(!f.nav.reachable(west, east));
    assert!(f.nav.find_path(west, east).is_none());
    let field = FlowField::compute(&f.nav, &[east]);
    assert!(!field.reaches(west));
    // The result matches a map built from scratch with the same blockers.
    let mut fresh = NavGrid::default();
    let mut changes = NavChanges::default();
    for tile in gap.tiles() {
        changes.blocked(tile, true);
    }
    fresh.remember_blocked(&changes);
    fresh.rebuild(&f.src());
    assert_eq!(f.nav.flags, fresh.flags);
    assert_same_components(&f.nav, &fresh, 0);
    // A rebuild keeps the blocked tiles.
    f.rebuild();
    assert!(!f.nav.reachable(west, east));
    // Undocking opens it again.
    f.blockers.clear(key(1));
    assert!(f.sync());
    assert!(f.nav.reachable(west, east));
    assert!(f.cost(west, east).is_some());
}

#[test]
fn walkers_can_leave_a_tile_that_becomes_blocked() {
    let mut f = Fixture::new(48, 48, 1);
    let standing = t(20, 20);
    let goal = t(40, 20);
    let hull = TileRect::from_corners(t(17, 17), t(23, 23));
    f.blockers.set(key(1), hull.tiles().collect());
    f.sync();
    assert!(!f.nav.is_walkable(standing));
    assert!(
        f.nav.find_path(standing, goal).is_none(),
        "no route from a blocked tile"
    );
    // The nearest walkable tile is just off the hull, and leads on.
    let out = f.nav.nearest_walkable(standing, 8).unwrap();
    assert!(!hull.contains(out));
    let (dx, dz) = (out.x - standing.x, out.z - standing.z);
    assert_eq!(dx * dx + dz * dz, 16, "four tiles straight out: {out:?}");
    let path = f.nav.find_path(out, goal).unwrap();
    check_path(&f.nav, &path, out, goal);
    // Too small a radius finds nothing, as for any unwalkable tile.
    assert_eq!(f.nav.nearest_walkable(standing, 3), None);
}

/// A field matches one computed from scratch: the same distances everywhere,
/// and every next step legal and on a cheapest route.
fn assert_same_field(nav: &NavGrid, field: &FlowField, goals: &[TilePos]) {
    let fresh = FlowField::compute(nav, goals);
    assert_eq!(field.len(), fresh.len(), "tiles reached");
    for i in 0..nav.dims.tile_count() {
        let tile = nav.dims.tile(i);
        let d = field.distance(tile);
        assert_eq!(d, fresh.distance(tile), "distance at {tile:?}");
        if let (Some(d), Some(next)) = (d, field.next(tile)) {
            let cost = nav.step_cost(tile, next).expect("a legal step");
            assert_eq!(
                field.distance(next).unwrap() + cost,
                d,
                "step from {tile:?}"
            );
        }
    }
}

#[test]
fn flow_fields_skip_changes_that_cannot_touch_them() {
    let mut f = Fixture::new(96, 64, 2);
    // A sealed room in the east half; the goal is in the west.
    f.wall_run((60, 10), (90, 10), 0);
    f.wall_run((60, 50), (90, 50), 0);
    f.wall_run((60, 10), (60, 50), 0);
    f.wall_run((90, 10), (90, 50), 0);
    f.sync();
    let mut fields = FlowFields::default();
    let goal = t(10, 30);
    let field = fields.get(&f.nav, goal);
    // Building inside the room, and upstairs, changes the map but not the field.
    f.place("tank", 70, 20, 0, 0);
    f.wall_run((65, 30), (85, 30), 0);
    f.floor(
        TileRect::from_corners(TilePos::new(0, 0, 1), TilePos::new(20, 20, 1)),
        FloorId(1),
    );
    assert!(f.sync());
    assert!(field.is_current(&f.nav));
    assert_eq!(field.revision(), f.nav.revision());
    let again = fields.get(&f.nav, goal);
    assert!(Arc::ptr_eq(&field, &again), "the same field, untouched");
    assert_eq!((fields.computed(), fields.repaired()), (1, 0));
    // A change the field reaches is seen.
    f.place("cabinet", 30, 30, 0, 0);
    f.sync();
    assert!(!field.is_current(&f.nav));
    let repaired = fields.get(&f.nav, goal);
    assert_eq!((fields.computed(), fields.repaired()), (1, 1));
    assert_same_field(&f.nav, &repaired, &[goal]);
    // Opening the room: the field grows into it.
    f.unwall(Edge::new(60, 30, 0, EdgeAxis::Z));
    f.sync();
    let grown = fields.get(&f.nav, goal);
    assert!(grown.reaches(t(75, 40)));
    assert_same_field(&f.nav, &grown, &[goal]);
    // A rebuild cannot be traced: the field is computed again.
    f.rebuild();
    fields.get(&f.nav, goal);
    assert_eq!(fields.computed(), 2);
}

#[test]
fn flow_fields_repair_to_what_a_fresh_compute_gives() {
    let mut f = scattered_on(17, 72, 64, 2, 140, 90);
    // Two levels joined by stairs, so repairs cross links too.
    f.floor(
        TileRect::from_corners(TilePos::new(20, 20, 1), TilePos::new(50, 40, 1)),
        FloorId(1),
    );
    let mut stairs = Some(f.place("stairs", 30, 41, 0, 0)); // landing (30, 40, 1)
    f.rebuild();
    let link = f
        .nav
        .stairs_link(stairs.unwrap())
        .expect("stairs make a link");
    assert_eq!((link.from, link.to), (t(30, 45), TilePos::new(30, 40, 1)));
    let mut fields = FlowFields::default();
    let goals_a = [t(36, 32)];
    let goals_b = [t(5, 5), TilePos::new(45, 25, 1)];
    let mut rng = Rng(77);
    let mut placed: Vec<Entity> = Vec::new();
    for step in 0..120 {
        let (x, z) = (rng.below(72), rng.below(64));
        let level = (rng.below(5) == 0) as Level;
        let op = if step % 10 == 9 { 7 } else { rng.below(7) };
        match op {
            7 => {
                // Take the stairs away, or put them back: the link comes and goes.
                match stairs.take() {
                    Some(e) => f.remove(e),
                    None => stairs = Some(f.place("stairs", 30, 41, 0, 0)),
                }
            }
            0 | 1 => f.wall_run((x, z), ((x + 1 + rng.below(6)).min(71), z), level),
            2 => f.unwall(Edge::new(x, z, level, EdgeAxis::X)),
            3 => placed.push(f.place("cabinet", x, z, level, 0)),
            4 if !placed.is_empty() => {
                let e = placed.swap_remove(rng.below(placed.len() as i32) as usize);
                f.remove(e);
            }
            5 => {
                let tiles: Vec<TilePos> = TileRect::from_corners(t(x, z), t(x + 3, z + 2))
                    .tiles()
                    .collect();
                f.blockers.set(key(rng.below(3) as u32), tiles);
            }
            _ => f.blockers.clear(key(rng.below(3) as u32)),
        }
        f.sync();
        for goals in [&goals_a[..], &goals_b[..]] {
            let field = fields.get_any(&f.nav, goals);
            assert!(field.is_current(&f.nav), "step {step}");
            assert_same_field(&f.nav, &field, goals);
        }
    }
    assert!(
        fields.repaired() > 100,
        "mostly repaired: {}",
        fields.repaired()
    );
}

// ---------------------------------------------------------------------------
// Stairs

fn up(x: i32, z: i32) -> TilePos {
    TilePos::new(x, z, 1)
}

impl Fixture {
    /// Floor over `rect` on `level`, with the stairwell of any stairs below
    /// left open, as the build crate does.
    fn upstairs(&mut self, rect: TileRect) {
        self.floor(rect, FloorId(1));
    }

    /// Stairs the way the build crate places them: the stairwell cut.
    fn stairs(&mut self, x: i32, z: i32, level: Level, turns: u8) -> (Entity, StairsLayout) {
        self.flight("stairs", x, z, level, turns)
    }

    /// Stairs of definition `def`, the stairwell cut.
    fn flight(&mut self, def: &str, x: i32, z: i32, level: Level, turns: u8) -> (Entity, StairsLayout) {
        let entity = self.place(def, x, z, level, turns);
        let layout = StairsLayout::of(self.objects.get(entity).unwrap());
        for tile in layout.stairwell() {
            if self.grid.set_floor(tile, FloorId::NONE) {
                self.changes.chunk(tile.chunk());
            }
        }
        (entity, layout)
    }
}

/// The index of the step from `a` to `b` in a route.
fn crossing(path: &NavPath, a: TilePos, b: TilePos) -> Option<usize> {
    path.tiles.windows(2).position(|pair| pair == [a, b])
}

#[test]
fn stairs_join_levels_both_ways() {
    let mut f = Fixture::new(48, 48, 2);
    f.upstairs(TileRect::from_corners(up(10, 10), up(30, 30)));
    let (stairs, s) = f.stairs(15, 20, 0, 0);
    assert!(f.sync());
    assert_eq!((s.entry, s.landing), (t(15, 24), up(15, 19)));
    for tile in s.tiles() {
        assert!(!f.nav.is_walkable(tile), "stair tiles block the ground");
    }
    for tile in s.stairwell() {
        assert!(!f.nav.is_walkable(tile), "the stairwell is a hole");
    }
    assert!(f.nav.can_step(s.entry, s.landing) && f.nav.can_step(s.landing, s.entry));
    assert_eq!(
        f.nav.step_cost(s.entry, s.landing),
        Some(STAIRS_COST),
        "six metres of walking"
    );

    // The link, as walkers and the client see it.
    let link = f.nav.link_step(s.entry, s.landing).unwrap();
    assert_eq!(link.kind, LinkKind::Stairs);
    assert_eq!(link.stairs_entity(), Some(stairs));
    assert!(link.is_up());
    assert_eq!(link.start, Vec3::new(15.5, 0.0, 24.5));
    assert_eq!(link.end, Vec3::new(15.5, 3.0, 19.5));
    assert!((link.length - 6.0).abs() < 1e-5);
    assert_eq!(
        link.height_at(Vec3::new(15.5, 0.0, 24.2)),
        0.0,
        "flat at the foot"
    );
    assert!((link.height_at(Vec3::new(15.5, 0.0, 22.0)) - 1.5).abs() < 1e-5);
    assert!((link.point_at(1.0) - link.end).length() < 1e-5);
    let down = f.nav.link_step(s.landing, s.entry).unwrap();
    assert!(!down.is_up());
    assert_eq!((down.start, down.end), (link.end, link.start));
    assert!(
        f.nav.link_step(s.entry, s.entry.offset(1, 0)).is_none(),
        "a grid step"
    );
    assert_eq!(f.nav.links().count(), 1);
    assert_eq!(f.nav.stairs_link(stairs), Some(link));

    // Up and back down, at the cost of the walk.
    let (ground, top) = (t(2, 40), up(25, 12));
    assert!(f.nav.reachable(ground, top));
    let path = f.nav.find_path(ground, top).unwrap();
    check_path(&f.nav, &path, ground, top);
    assert!(
        crossing(&path, s.entry, s.landing).is_some(),
        "climbs the stairs"
    );
    let expected = octile(15 - 2, 24 - 40) + 60 + octile(25 - 15, 12 - 19);
    assert_eq!(f.nav.path_cost(&path), Some(expected));
    let back = f.nav.find_path(top, ground).unwrap();
    check_path(&f.nav, &back, top, ground);
    assert!(crossing(&back, s.landing, s.entry).is_some());
    assert_eq!(f.nav.path_cost(&back), Some(expected));

    // Waypoints keep both ends of the climb, one after the other, and walk
    // straight lines on each level.
    let points = f.nav.waypoints(&path);
    let i = points
        .iter()
        .position(|&p| p == s.entry)
        .expect("the entry");
    assert_eq!(points[i + 1], s.landing);
    assert_eq!((points[0], *points.last().unwrap()), (ground, top));
    for pair in points.windows(2) {
        if pair[0].level == pair[1].level {
            assert!(f.nav.clear_line(pair[0], pair[1]), "{pair:?}");
        } else {
            assert_eq!(pair, [s.entry, s.landing]);
        }
    }
    // Straight up from under the landing still walks round to the foot.
    let under = t(15, 18);
    let path = f.nav.find_path(under, up(15, 17)).unwrap();
    let points = f.nav.waypoints(&path);
    assert!(points.contains(&s.entry) && points.contains(&s.landing));
}

#[test]
fn stairs_links_follow_the_objects() {
    let mut f = Fixture::new(40, 40, 2);
    f.upstairs(TileRect::from_corners(up(5, 5), up(30, 30)));
    f.sync();
    let (ground, top) = (t(2, 2), up(20, 20));
    assert!(!f.nav.reachable(ground, top));
    let before = f.nav.revision();
    let (stairs, s) = f.stairs(10, 10, 0, 1);
    assert!(f.sync());
    assert!(f.nav.revision() > before);
    assert!(f.nav.reachable(ground, top));
    assert!(f.nav.stairs_link(stairs).is_some());

    // Loading a world that has stairs makes the same link.
    let loaded = NavGrid::build(&f.src());
    assert_eq!(
        loaded.links().collect::<Vec<_>>(),
        f.nav.links().collect::<Vec<_>>()
    );
    assert!(loaded.reachable(ground, top));
    assert_eq!(
        loaded.find_path(ground, top).map(|p| loaded.path_cost(&p)),
        f.nav.find_path(ground, top).map(|p| f.nav.path_cost(&p))
    );

    // The link needs both ends: a hull on the landing closes it.
    f.blockers.set(key(1), vec![s.landing]);
    f.sync();
    assert!(!f.nav.reachable(ground, top));
    assert!(!f.nav.can_step(s.entry, s.landing));
    assert!(f.nav.link_step(s.entry, s.landing).is_some(), "still there");
    f.blockers.clear(key(1));
    f.sync();
    assert!(f.nav.reachable(ground, top));

    // Bulldozing removes it.
    let before = f.nav.revision();
    f.remove(stairs);
    assert!(f.sync());
    assert!(f.nav.revision() > before);
    assert!(!f.nav.reachable(ground, top));
    assert!(f.nav.find_path(ground, top).is_none());
    assert!(f.nav.links().next().is_none());
    assert!(f.nav.is_walkable(s.front), "the stair tiles are free again");
    // Stairs that are replaced by others elsewhere move the link.
    let (_, moved) = f.stairs(25, 10, 0, 0);
    f.sync();
    assert_eq!(
        f.nav.links().map(|l| (l.from, l.to)).collect::<Vec<_>>(),
        [(moved.entry, moved.landing)]
    );
    assert!(f.nav.reachable(ground, top));
}

#[test]
fn routes_take_the_nearer_staircase() {
    let mut f = Fixture::new(80, 40, 2);
    f.upstairs(TileRect::from_corners(up(5, 5), up(74, 20)));
    let (_, west) = f.stairs(10, 10, 0, 0); // entry (10, 14), landing (10, 9, 1)
    let (_, east) = f.stairs(70, 10, 0, 0); // entry (70, 14), landing (70, 9, 1)
    f.sync();
    for (from, to, near, far) in [
        (t(5, 30), up(20, 8), west, east),
        (t(75, 30), up(60, 8), east, west),
        (up(15, 6), t(12, 35), west, east),
    ] {
        let path = f.nav.find_path(from, to).unwrap();
        check_path(&f.nav, &path, from, to);
        let uses = |s: StairsLayout| {
            crossing(&path, s.entry, s.landing).is_some()
                || crossing(&path, s.landing, s.entry).is_some()
        };
        assert!(uses(near) && !uses(far), "{from:?} -> {to:?}");
    }
    // The flow field to an upstairs goal sends each side to its own stairs.
    let goal = up(40, 8);
    let field = FlowField::compute(&f.nav, &[goal]);
    assert_eq!(field.next(west.entry), Some(west.landing));
    assert_eq!(field.next(east.entry), Some(east.landing));
    for from in [t(5, 30), t(75, 30), t(40, 39)] {
        let cost = f.cost(from, goal).unwrap();
        assert_eq!(field.distance(from), Some(cost), "from {from:?}");
        let route = field.path_from(from).unwrap();
        check_path(&f.nav, &route, from, goal);
        assert_eq!(f.nav.path_cost(&route), Some(cost));
    }
    // To the nearest of goals on both levels.
    let goals = [up(72, 18), t(2, 2)];
    let (index, path) = f.nav.find_path_to_any(t(60, 30), &goals).unwrap();
    assert_eq!(index, 0, "upstairs via the east stairs is nearer");
    assert!(crossing(&path, east.entry, east.landing).is_some());
}

#[test]
fn three_levels_chain_through_two_staircases() {
    let mut f = Fixture::new(48, 48, 3);
    f.upstairs(TileRect::from_corners(up(5, 5), up(40, 40)));
    f.floor(
        TileRect::from_corners(TilePos::new(5, 5, 2), TilePos::new(40, 40, 2)),
        FloorId(1),
    );
    let (_, first) = f.stairs(10, 20, 0, 0); // up to (10, 19, 1)
    let (_, second) = f.stairs(30, 20, 1, 1); // on level 1, entry (34, 20, 1)
    f.sync();
    assert_eq!(second.landing, TilePos::new(29, 20, 2));
    let (ground, top) = (t(2, 44), TilePos::new(35, 35, 2));
    assert!(f.nav.reachable(ground, top));
    let path = f.nav.find_path(ground, top).unwrap();
    check_path(&f.nav, &path, ground, top);
    let a = crossing(&path, first.entry, first.landing).expect("first flight");
    let b = crossing(&path, second.entry, second.landing).expect("second flight");
    assert!(a < b);
    let cost = f.nav.path_cost(&path).unwrap();
    let expected = f.cost(ground, first.entry).unwrap()
        + 60
        + f.cost(first.landing, second.entry).unwrap()
        + 60
        + f.cost(second.landing, top).unwrap();
    assert_eq!(cost, expected);
    // A flow field agrees, and so do the waypoints.
    let field = FlowField::compute(&f.nav, &[top]);
    assert_eq!(field.distance(ground), Some(cost));
    let points = f.nav.waypoints(&path);
    let i = points.iter().position(|&p| p == first.entry).unwrap();
    let j = points.iter().position(|&p| p == second.entry).unwrap();
    assert_eq!(
        (points[i + 1], points[j + 1]),
        (first.landing, second.landing)
    );
    // And back down.
    let back = f.nav.find_path(top, ground).unwrap();
    assert_eq!(f.nav.path_cost(&back), Some(cost));
}

#[test]
fn routes_between_levels_are_shortest() {
    // Random queries over two linked levels: A* with the heuristic through
    // links finds the same cost as an exhaustive Dijkstra.
    let mut f = scattered_on(41, 64, 64, 2, 120, 60);
    f.upstairs(TileRect::from_corners(up(4, 4), up(60, 30)));
    f.upstairs(TileRect::from_corners(up(30, 31), up(60, 60)));
    for (x, z, turns) in [(8, 34, 2), (50, 2, 2), (2, 20, 1), (40, 44, 3)] {
        f.stairs(x, z, 0, turns);
    }
    f.rebuild();
    assert!(f.nav.links().count() >= 3);
    let mut rng = Rng(3);
    let mut compared = 0;
    for _ in 0..80 {
        let a = TilePos::new(rng.below(64), rng.below(64), (rng.below(2)) as Level);
        let b = TilePos::new(rng.below(64), rng.below(64), (rng.below(2)) as Level);
        let field = FlowField::compute(&f.nav, &[b]);
        let found = f.nav.find_path(a, b);
        assert_eq!(found.is_some(), field.reaches(a), "{a:?} -> {b:?}");
        if let Some(path) = found {
            check_path(&f.nav, &path, a, b);
            assert_eq!(f.nav.path_cost(&path), field.distance(a), "{a:?} -> {b:?}");
            compared += 1;
        }
    }
    assert!(compared > 20, "{compared}");
    // Many goals over both levels.
    for _ in 0..20 {
        let from = TilePos::new(rng.below(64), rng.below(64), 0);
        let goals: Vec<TilePos> = (0..20)
            .map(|_| TilePos::new(rng.below(64), rng.below(64), (rng.below(2)) as Level))
            .collect();
        let field = FlowField::compute(&f.nav, &goals);
        let found = f.nav.find_path_to_any(from, &goals);
        assert_eq!(
            found.as_ref().and_then(|(_, p)| f.nav.path_cost(p)),
            field.distance(from)
        );
    }
}

// ---------------------------------------------------------------------------
// Doorways

#[test]
fn doorways_open_straight_through_but_not_past_their_posts() {
    let centre = t(5, 5);
    let cases = [
        (centre.north_edge(), (0, -1)),
        (centre.east_edge(), (1, 0)),
        (centre.south_edge(), (0, 1)),
        (centre.west_edge(), (-1, 0)),
    ];
    for (edge, (dx, dz)) in cases {
        let mut f = Fixture::new(12, 12, 1);
        f.door(edge);
        f.sync();
        assert!(f.nav.is_doorway(edge));
        let other = centre.offset(dx, dz);
        assert!(f.nav.can_step(centre, other), "{edge:?} lets a walker through");
        assert!(f.nav.can_step(other, centre), "{edge:?} both ways");
        assert_eq!(f.nav.step_cost(centre, other), Some(STEP_COST));
        // No diagonal through either end of the doorway: each passes a post.
        for corner in [edge.start(), edge.end()] {
            for (from, to) in [
                (t(corner.x - 1, corner.z - 1), t(corner.x, corner.z)),
                (t(corner.x, corner.z - 1), t(corner.x - 1, corner.z)),
            ] {
                assert!(!f.nav.can_step(from, to), "{from:?} -> {to:?} past {corner:?}");
                assert!(!f.nav.can_step(to, from), "{to:?} -> {from:?} past {corner:?}");
            }
        }
        // A diagonal clear of both posts is untouched.
        let far = centre.offset(-3 * dz.abs(), -3 * dx.abs());
        assert!(f.nav.can_step(far, far.offset(1, 1)));
    }
}

#[test]
fn routes_go_through_the_doorway_and_not_the_wall_beside_it() {
    let mut f = Fixture::new(24, 24, 1);
    // A wall right across the site along z = 10, with one doorway at x = 15.
    f.wall_run((0, 10), (24, 10), 0);
    let door = t(15, 10).north_edge();
    f.door(door);
    f.sync();
    let (a, b) = (t(3, 16), t(3, 4));
    let path = f.nav.find_path(a, b).expect("a way through the doorway");
    check_path(&f.nav, &path, a, b);
    assert!(
        crossing(&path, t(15, 10), t(15, 9)).is_some(),
        "straight through the doorway: {:?}",
        path.tiles
    );
    // Every crossing of the wall line is at the doorway.
    for pair in path.tiles.windows(2) {
        if (pair[0].z >= 10) != (pair[1].z >= 10) {
            assert_eq!((pair[0].x, pair[1].x), (15, 15), "{pair:?}");
        }
    }
    // Up to the doorway, one step through, then away: 12 across and 6 down
    // each side, but no diagonal into or out of the doorway itself.
    let cost = f.nav.path_cost(&path).unwrap();
    assert_eq!(cost, f.cost(a, t(15, 10)).unwrap() + STEP_COST + f.cost(t(15, 9), b).unwrap());
    // Waypoints keep clear of the posts and pass through the opening.
    let points = f.nav.waypoints(&path);
    assert_segments_clear(&f, &points);
    assert!(f.nav.clear_line(t(15, 11), t(15, 8)), "straight through the middle");
    assert!(!f.nav.clear_line(t(14, 11), t(16, 8)), "a slant clips a post");
    assert!(!f.nav.clear_line(t(14, 12), t(14, 8)), "the wall beside it");
    // A flow field agrees.
    let field = FlowField::compute(&f.nav, &[b]);
    assert_eq!(field.distance(a), Some(cost));
    assert_eq!(field.next(t(15, 10)), Some(t(15, 9)));
}

#[test]
fn swapping_a_wall_for_a_doorway_and_back_updates_regions_and_fields() {
    let mut f = Fixture::new(64, 48, 1);
    // A closed room, goal inside.
    f.wall_run((20, 10), (30, 10), 0);
    f.wall_run((20, 20), (30, 20), 0);
    f.wall_run((20, 10), (20, 20), 0);
    f.wall_run((30, 10), (30, 20), 0);
    f.sync();
    let (inside, outside) = (t(25, 15), t(5, 30));
    let edge = Edge::new(30, 15, 0, EdgeAxis::Z);
    assert!(!f.nav.reachable(outside, inside));
    assert!(!f.nav.reaches_outdoors(inside));
    assert!(f.nav.reaches_outdoors(outside));
    let mut fields = FlowFields::default();
    let field = fields.get(&f.nav, inside);
    assert!(!field.reaches(outside));

    // A wall built in open floor changes the map but nothing's reach.
    let quiet = f.nav.connectivity();
    f.wall_run((40, 30), (45, 30), 0);
    assert!(f.sync());
    assert_eq!(f.nav.connectivity(), quiet, "nothing joined or split");

    // The wall becomes a doorway: the room opens.
    let before = f.nav.connectivity();
    f.door(edge);
    assert!(f.sync());
    assert!(f.nav.reachable(outside, inside));
    assert!(f.nav.reaches_outdoors(inside));
    let after = f.nav.connectivity();
    assert!(after.any > before.any && after.joined > before.joined);
    assert_eq!(after.split, before.split, "nothing split");
    let path = f.nav.find_path(outside, inside).unwrap();
    assert!(crossing(&path, t(30, 15), t(29, 15)).is_some());
    let opened = fields.get(&f.nav, inside);
    assert!(opened.reaches(outside));
    assert_same_field(&f.nav, &opened, &[inside]);

    // And back to a wall: shut again.
    let before = f.nav.connectivity();
    f.wall(edge);
    assert!(f.sync());
    assert!(!f.nav.reachable(outside, inside));
    assert!(!f.nav.reaches_outdoors(inside));
    let after = f.nav.connectivity();
    assert!(after.split > before.split);
    assert_eq!(after.joined, before.joined);
    let shut = fields.get(&f.nav, inside);
    assert!(!shut.reaches(outside));
    assert_same_field(&f.nav, &shut, &[inside]);
    assert!(fields.repaired() >= 2, "repaired, not recomputed");

    // A doorway beside another way in changes no reach either.
    f.door(edge);
    f.door(Edge::new(20, 15, 0, EdgeAxis::Z));
    f.sync();
    let both = f.nav.connectivity();
    f.wall(edge);
    assert!(f.sync());
    assert_eq!(f.nav.connectivity(), both, "still open on the west");
    assert!(f.nav.reachable(outside, inside));
}

#[test]
fn outdoors_is_the_site_edge_and_the_landing_pads() {
    let mut data_pad = data();
    data_pad.objects.push(
        ron::from_str(
            "(id: \"landing_pad\", name: \"Pad\", category: structures, footprint: (4, 4), \
             blocks_movement: false, cost: 0, layer: ground, kind: landing_pad)",
        )
        .unwrap(),
    );
    let mut f = Fixture::new(48, 48, 2);
    f.data = data_pad;
    f.rebuild();
    // A walled compound in the middle of the site.
    f.wall_run((10, 10), (30, 10), 0);
    f.wall_run((10, 30), (30, 30), 0);
    f.wall_run((10, 10), (10, 30), 0);
    f.wall_run((30, 10), (30, 30), 0);
    f.sync();
    let inside = t(20, 20);
    assert!(f.nav.is_walkable(inside) && !f.nav.reaches_outdoors(inside));
    assert!(f.nav.reaches_outdoors(t(0, 0)) && f.nav.reaches_outdoors(t(40, 40)));
    assert!(!f.nav.reaches_outdoors(TilePos::new(20, 20, 1)), "no floor");
    // A pad inside makes the compound somewhere visitors arrive.
    let before = f.nav.regions_revision();
    let pad = f.place("landing_pad", 14, 14, 0, 0);
    f.sync();
    assert!(f.nav.reaches_outdoors(inside));
    assert!(f.nav.regions_revision() > before);
    // Upstairs over the compound, joined by stairs, is reached too.
    f.upstairs(TileRect::from_corners(up(12, 12), up(28, 28)));
    let (_, s) = f.stairs(24, 16, 0, 0);
    f.sync();
    assert!(f.nav.reaches_outdoors(up(20, 14)));
    assert!(f.nav.reaches_outdoors(s.landing));
    // Without the pad, neither.
    f.remove(pad);
    f.sync();
    assert!(!f.nav.reaches_outdoors(inside));
    assert!(!f.nav.reaches_outdoors(up(20, 14)));
    let fresh = NavGrid::build(&f.src());
    assert!(!fresh.reaches_outdoors(inside));
}


#[test]
fn wide_stairs_are_two_links_side_by_side() {
    for turns in 0..4 {
        let mut f = Fixture::new(48, 48, 2);
        f.upstairs(TileRect::from_corners(up(5, 5), up(40, 40)));
        let (stairs, s) = f.flight("stairs_wide", 20, 20, 0, turns);
        assert!(f.sync());
        assert_eq!(s.width, 2);
        let links: Vec<LinkStep> = f.nav.stairs_links(stairs).collect();
        assert_eq!(links.len(), 2, "turns {turns}");
        assert_eq!(f.nav.stairs_link(stairs), Some(links[0]));
        for (link, column) in links.iter().zip(s.columns()) {
            assert_eq!((link.from, link.to), (column.entry, column.landing));
            assert_eq!(link.cost, STAIRS_COST);
            assert_eq!(link.stairs, Some((stairs, column)));
            assert!(f.nav.can_step(column.entry, column.landing));
            assert!((link.height_at(link.point_at(0.5)) - 1.5).abs() < 1e-5);
        }
        for tile in s.tiles() {
            assert!(!f.nav.is_walkable(tile));
        }
        for tile in s.stairwell() {
            assert!(!f.nav.is_walkable(tile));
        }
        // Each column is used from its own side: a walker beside column 1
        // climbs column 1.
        let one = s.column(1);
        let start = one.entry.offset(one.facing.x * 3, one.facing.y * 3);
        let goal = one.landing.offset(-one.facing.x * 3, -one.facing.y * 3);
        let path = f.nav.find_path(start, goal).unwrap();
        check_path(&f.nav, &path, start, goal);
        assert!(crossing(&path, one.entry, one.landing).is_some(), "turns {turns}");
        assert_eq!(f.nav.path_cost(&path), Some(6 * STEP_COST + STAIRS_COST));
        // Blocking one column's landing leaves the other.
        f.blockers.set(key(1), vec![one.landing]);
        f.sync();
        assert!(!f.nav.can_step(one.entry, one.landing));
        let path = f.nav.find_path(start, goal).unwrap();
        let zero = s.column(0);
        assert!(crossing(&path, zero.entry, zero.landing).is_some());
        // A flow field to the top sends each column's foot up its own column.
        f.blockers.clear(key(1));
        f.sync();
        let field = FlowField::compute(&f.nav, &[goal]);
        assert_eq!(field.next(one.entry), Some(one.landing));
        assert_eq!(field.distance(start), Some(6 * STEP_COST + STAIRS_COST));
        let mut fields = FlowFields::default();
        fields.get(&f.nav, goal);
        // Bulldozing takes both links away, and the field follows.
        f.remove(stairs);
        f.sync();
        assert!(f.nav.links().next().is_none());
        assert!(!f.nav.reachable(start, goal));
        let gone = fields.get(&f.nav, goal);
        assert!(!gone.reaches(start));
        assert_same_field(&f.nav, &gone, &[goal]);
    }
}

#[test]
fn routes_stay_shortest_with_many_staircases() {
    // More stairs than the heuristic once allowed (64), scattered over
    // islands of upper floor: A* through links matches an exhaustive
    // Dijkstra, and the heuristic still steers it.
    let mut f = scattered_on(5, 128, 128, 2, 150, 60);
    let mut rng = Rng(99);
    let mut flights = 0;
    for gz in 0..10 {
        for gx in 0..10 {
            let (x, z) = (4 + gx * 12, 4 + gz * 12);
            f.upstairs(TileRect::from_corners(up(x, z), up(x + 8, z + 6)));
            // Facing +Z three tiles in: entry (x + 3, z + 7), landing (x + 3, z + 2, 1).
            let tiles = TileRect::from_corners(t(x + 2, z + 2), t(x + 4, z + 8));
            let clear: Vec<Entity> = f
                .objects
                .iter()
                .filter(|(_, o)| o.tiles().any(|tile| tiles.contains(tile)))
                .map(|(e, _)| e)
                .collect();
            for e in clear {
                f.remove(e);
            }
            for i in 0..4 {
                f.unwall(t(x + 3, z + 3 + i).west_edge());
                f.unwall(t(x + 3, z + 3 + i).east_edge());
            }
            f.stairs(x + 3, z + 3, 0, 0);
            flights += 1;
            // Some islands get a second way down on the other side.
            if rng.below(3) == 0 {
                f.stairs(x + 7, z + 2, 0, 2);
                flights += 1;
            }
        }
    }
    f.rebuild();
    assert!(f.nav.links().count() > 64, "{} links", f.nav.links().count());
    assert_eq!(f.nav.links().count(), flights);
    let mut compared = 0;
    // A tile on the ground, or on some island upstairs.
    let pick = |rng: &mut Rng, upstairs: bool| {
        if upstairs {
            let (gx, gz) = (rng.below(10), rng.below(10));
            up(4 + gx * 12 + rng.below(9), 4 + gz * 12 + rng.below(7))
        } else {
            t(rng.below(128), rng.below(128))
        }
    };
    for i in 0..80 {
        // Mostly between levels, which is what the heuristic is for.
        let a = pick(&mut rng, i % 4 == 0);
        let b = pick(&mut rng, i % 4 != 3);
        let field = FlowField::compute(&f.nav, &[b]);
        let found = f.nav.find_path(a, b);
        assert_eq!(found.is_some(), field.reaches(a), "{a:?} -> {b:?}");
        if let Some(path) = found {
            check_path(&f.nav, &path, a, b);
            assert_eq!(f.nav.path_cost(&path), field.distance(a), "{a:?} -> {b:?}");
            if a.level != b.level {
                compared += 1;
                // Steered: far fewer nodes than the field had to settle.
                assert!(
                    last_search_expanded() <= field.len(),
                    "{} expanded for {} reached",
                    last_search_expanded(),
                    field.len()
                );
            }
        }
    }
    assert!(compared > 15, "{compared}");
}
