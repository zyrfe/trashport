//! Timings on a 512 x 512 site with scattered walls, rooms and objects.
//!
//! Ignored by default. Run in release mode:
//!
//! ```text
//! cargo test -p nav --release --test perf -- --ignored --nocapture
//! ```

use std::time::{Duration, Instant};

use bevy::prelude::*;
use build::ObjectIndex;
use grid::Grid;
use nav::{FlowField, FlowFields, NavChanges, NavGrid, NavSources};
use protocol::build::{FloorId, PlacedObject, WallId};
use protocol::coords::{Edge, EdgeAxis, Rotation, TilePos, TileRect, Vertex, WallRun};
use protocol::defs::{GameData, MapDef, ObjectDef};
use protocol::site::Site;

const SIZE: i32 = 512;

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

fn object(id: &str, footprint: (u8, u8), blocks: bool, layer: &str) -> ObjectDef {
    // Parsed from RON, so fields added later with defaults need no change here.
    ron::from_str(&format!(
        "(id: {id:?}, name: {id:?}, category: props, footprint: {footprint:?}, \
         blocks_movement: {blocks}, cost: 0, layer: {layer})"
    ))
    .expect("object definition")
}

fn data() -> GameData {
    GameData {
        objects: vec![
            object("cabinet", (1, 1), true, "standard"),
            object("counter", (2, 1), true, "standard"),
            object("tank", (3, 2), true, "standard"),
            object("pad", (12, 12), false, "ground"),
            ron::from_str(
                "(id: \"stairs\", name: \"Stairs\", category: structures, \
                 footprint: (1, 4), cost: 0, kind: stairs)",
            )
            .expect("stairs definition"),
        ],
        walls: vec![
            ron::from_str("(id: \"panel\", name: \"Panel\", color: (0, 0, 0), cost: 0)")
                .expect("wall definition"),
            ron::from_str(
                "(id: \"doorway\", name: \"Doorway\", color: (0, 0, 0), cost: 0, passable: true)",
            )
            .expect("doorway definition"),
        ],
        maps: vec![MapDef {
            id: "big".into(),
            name: "Big".into(),
            size: (SIZE as u32, SIZE as u32),
            levels: 2,
            start_focus: (0.0, 0.0),
        }],
        ..Default::default()
    }
}

struct World {
    site: Site,
    grid: Grid,
    objects: ObjectIndex,
    data: GameData,
    next: u32,
    /// Rooms with floor upstairs: `(x, z, w, d)`.
    upstairs: Vec<(i32, i32, i32, i32)>,
}

impl World {
    fn src(&self) -> NavSources<'_> {
        NavSources {
            site: &self.site,
            grid: &self.grid,
            objects: &self.objects,
            data: &self.data,
        }
    }

    fn walls(&mut self, a: (i32, i32), b: (i32, i32), changes: &mut NavChanges) {
        let run = WallRun::between(Vertex::new(a.0, a.1, 0), Vertex::new(b.0, b.1, 0));
        for edge in run.edges() {
            self.grid.set_wall(edge, WallId(1));
            changes.chunk(edge.owner_tile().chunk());
        }
    }

    fn place(&mut self, def: &str, x: i32, z: i32, turns: u8) {
        self.place_on(def, TilePos::new(x, z, 0), turns);
    }

    fn place_on(&mut self, def: &str, origin: TilePos, turns: u8) {
        let def = self.data.object(def).unwrap();
        let rotation = Rotation::quarter_turns(turns);
        let object = PlacedObject {
            def: def.id.clone(),
            origin,
            rotation,
            size: def.footprint().rotated(rotation),
            layer: def.layer,
            owner: None,
        };
        self.objects
            .insert(Entity::from_raw_u32(self.next).unwrap(), object);
        self.next += 1;
    }
}

/// Rooms with doors, a sealed vault, wall fragments and furniture.
fn world() -> (World, TilePos) {
    let data = data();
    let mut w = World {
        site: Site::from_map(&data.maps[0]),
        grid: Grid::default(),
        objects: ObjectIndex::default(),
        data,
        next: 1,
        upstairs: Vec::new(),
    };
    let mut ignore = NavChanges::default();
    let mut rng = Rng(0x5eed);
    // Rooms: boxes with one or two door gaps.
    for _ in 0..120 {
        let (x, z) = (4 + rng.below(SIZE - 40), 4 + rng.below(SIZE - 40));
        let (rw, rd) = (8 + rng.below(24), 8 + rng.below(24));
        w.walls((x, z), (x + rw, z), &mut ignore);
        w.walls((x, z + rd), (x + rw, z + rd), &mut ignore);
        w.walls((x, z), (x, z + rd), &mut ignore);
        w.walls((x + rw, z), (x + rw, z + rd), &mut ignore);
        for _ in 0..1 + rng.below(2) {
            let edge = match rng.below(4) {
                0 => Edge::new(x + 1 + rng.below(rw - 2), z, 0, EdgeAxis::X),
                1 => Edge::new(x + 1 + rng.below(rw - 2), z + rd, 0, EdgeAxis::X),
                2 => Edge::new(x, z + 1 + rng.below(rd - 2), 0, EdgeAxis::Z),
                _ => Edge::new(x + rw, z + 1 + rng.below(rd - 2), 0, EdgeAxis::Z),
            };
            w.grid.set_wall(edge, WallId::NONE);
        }
        // Upstairs floor over some rooms.
        if rng.below(3) == 0 {
            let rect = TileRect::from_corners(
                TilePos::new(x, z, 1),
                TilePos::new(x + rw - 1, z + rd - 1, 1),
            );
            for tile in rect.tiles() {
                w.grid.set_floor(tile, FloorId(1));
            }
            w.upstairs.push((x, z, rw, rd));
        }
    }
    // Loose wall fragments.
    for _ in 0..3000 {
        let (x, z) = (1 + rng.below(SIZE - 2), 1 + rng.below(SIZE - 2));
        let len = 2 + rng.below(14);
        let b = if rng.below(2) == 0 {
            ((x + len).min(SIZE - 1), z)
        } else {
            (x, (z + len).min(SIZE - 1))
        };
        w.walls((x, z), b, &mut ignore);
    }
    // Furniture and pads.
    let defs = ["cabinet", "counter", "tank", "cabinet", "counter", "pad"];
    for _ in 0..5000 {
        let def = defs[rng.below(defs.len() as i32) as usize];
        let (x, z) = (rng.below(SIZE - 12), rng.below(SIZE - 12));
        w.place(def, x, z, rng.below(4) as u8);
    }
    // A sealed vault for the unreachable query.
    let vault = (300, 300);
    w.walls(vault, (vault.0 + 12, vault.1), &mut ignore);
    w.walls(
        (vault.0, vault.1 + 12),
        (vault.0 + 12, vault.1 + 12),
        &mut ignore,
    );
    w.walls(vault, (vault.0, vault.1 + 12), &mut ignore);
    w.walls(
        (vault.0 + 12, vault.1),
        (vault.0 + 12, vault.1 + 12),
        &mut ignore,
    );
    let inside = TilePos::new(vault.0 + 6, vault.1 + 6, 0);
    w.objects = {
        // Nothing inside the vault, so the inside tile is walkable.
        let mut kept = ObjectIndex::default();
        for (entity, object) in w.objects.iter() {
            if !TileRect::from_corners(
                TilePos::new(vault.0 - 12, vault.1 - 12, 0),
                TilePos::new(vault.0 + 12, vault.1 + 12, 0),
            )
            .contains(object.origin)
            {
                kept.insert(entity, object.clone());
            }
        }
        kept
    };
    (w, inside)
}

fn time<R>(mut f: impl FnMut() -> R, runs: usize) -> (Duration, Duration, R) {
    let mut times = Vec::with_capacity(runs);
    let mut out = None;
    for _ in 0..runs {
        let start = Instant::now();
        out = Some(f());
        times.push(start.elapsed());
    }
    times.sort();
    (times[0], times[runs / 2], out.unwrap())
}

fn ms(d: Duration) -> String {
    format!("{:.3} ms", d.as_secs_f64() * 1000.0)
}

#[test]
#[ignore = "timing; run in release with --ignored --nocapture"]
fn timings_on_a_512_site() {
    let (mut w, vault) = world();
    let (best, median, mut nav) = time(|| NavGrid::build(&w.src()), 5);
    println!(
        "site {SIZE} x {SIZE} x 2 levels, {} objects",
        w.objects.len()
    );
    println!("full build: best {}, median {}", ms(best), ms(median));
    println!("{nav:?}");

    let walkable = |nav: &NavGrid, x, z| nav.nearest_walkable(TilePos::new(x, z, 0), 8).unwrap();
    let a = walkable(&nav, 2, 2);
    let b = walkable(&nav, SIZE - 3, SIZE - 3);
    assert!(nav.reachable(a, b));
    let (best, median, path) = time(|| nav.find_path(a, b).unwrap(), 9);
    println!(
        "long find_path corner to corner ({} tiles, cost {}, {} expanded): best {}, median {}",
        path.len(),
        nav.path_cost(&path).unwrap(),
        nav::last_search_expanded(),
        ms(best),
        ms(median)
    );

    let mut rng = Rng(42);
    let mut worst = Duration::ZERO;
    let mut total = Duration::ZERO;
    let mut expanded = 0;
    let mut count = 0;
    while count < 40 {
        let a = walkable(&nav, rng.below(SIZE), rng.below(SIZE));
        let b = walkable(&nav, rng.below(SIZE), rng.below(SIZE));
        if (a.x - b.x).abs() + (a.z - b.z).abs() < 400 || !nav.reachable(a, b) {
            continue;
        }
        let start = Instant::now();
        nav.find_path(a, b).unwrap();
        let elapsed = start.elapsed();
        worst = worst.max(elapsed);
        total += elapsed;
        expanded += nav::last_search_expanded();
        count += 1;
    }
    println!(
        "40 random long find_path (Manhattan >= 400, {} expanded on average): mean {}, worst {}",
        expanded / count as usize,
        ms(total / count),
        ms(worst)
    );

    let mut short = Duration::ZERO;
    let mut found = 0u32;
    let mut tries = 0u32;
    while found < 1000 {
        let p = walkable(&nav, rng.below(SIZE), rng.below(SIZE));
        let near = |c: i32, d: i32| (c + d).clamp(0, SIZE - 1);
        let q = walkable(
            &nav,
            near(p.x, rng.below(81) - 40),
            near(p.z, rng.below(81) - 40),
        );
        tries += 1;
        let start = Instant::now();
        if nav.find_path(p, q).is_some() {
            found += 1;
        }
        short += start.elapsed();
    }
    println!(
        "short find_path (goal within 40 tiles), {tries} queries: mean {}",
        ms(short / tries)
    );

    let (best, median, points) = time(|| nav.waypoints(&path), 9);
    println!(
        "waypoints for the corner route ({} -> {} points): best {}, median {}",
        path.len(),
        points.len(),
        ms(best),
        ms(median)
    );

    assert!(nav.is_walkable(vault));
    let (best, median, none) = time(|| nav.find_path(a, vault), 101);
    assert!(none.is_none());
    println!(
        "unreachable find_path: best {}, median {}",
        ms(best),
        ms(median)
    );

    let goals: Vec<TilePos> = (0..8)
        .map(|_| walkable(&nav, rng.below(SIZE), rng.below(SIZE)))
        .collect();
    let (best, median, _) = time(|| nav.find_path_to_any(a, &goals), 9);
    println!(
        "find_path_to_any, 8 goals: best {}, median {}",
        ms(best),
        ms(median)
    );

    let centre = walkable(&nav, SIZE / 2, SIZE / 2);
    let (best, median, field) = time(|| FlowField::compute(&nav, &[centre]), 5);
    println!(
        "flow field from the centre ({} tiles reached): best {}, median {}",
        field.len(),
        ms(best),
        ms(median)
    );

    // One wall placed, then one object, then the wall taken away again.
    let mut changes = NavChanges::default();
    let mut times = Vec::new();
    for i in 0..20 {
        let (x, z) = (100 + i * 7, 200);
        let edge = Edge::new(x, z, 0, EdgeAxis::X);
        w.grid.set_wall(edge, WallId(1));
        changes.chunk(edge.owner_tile().chunk());
        let start = Instant::now();
        nav.update(&w.src(), &changes);
        times.push(start.elapsed());
        changes.clear();
    }
    times.sort();
    println!(
        "incremental update after one wall: best {}, median {}",
        ms(times[0]),
        ms(times[times.len() / 2])
    );

    let mut times = Vec::new();
    for i in 0..20 {
        let (x, z) = (100 + i * 9, 260);
        w.place("tank", x, z, 0);
        changes.tiles(TileRect::from_corners(
            TilePos::new(x, z, 0),
            TilePos::new(x + 2, z + 1, 0),
        ));
        let start = Instant::now();
        nav.update(&w.src(), &changes);
        times.push(start.elapsed());
        changes.clear();
    }
    times.sort();
    println!(
        "incremental update after one object: best {}, median {}",
        ms(times[0]),
        ms(times[times.len() / 2])
    );

    // The incremental result is the same as building from scratch.
    let fresh = NavGrid::build(&w.src());
    assert_eq!(fresh.revision(), 1);
    for _ in 0..200 {
        let p = walkable(&nav, rng.below(SIZE), rng.below(SIZE));
        let q = walkable(&nav, rng.below(SIZE), rng.below(SIZE));
        assert_eq!(nav.reachable(p, q), fresh.reachable(p, q));
    }
}

/// The worst case for a plain search: the straight line runs into a wall
/// that is open only at its far end, so everything in front of it looks
/// promising.
#[test]
#[ignore = "timing; run in release with --ignored --nocapture"]
fn timings_around_a_long_wall() {
    let data = data();
    let mut w = World {
        site: Site::from_map(&data.maps[0]),
        grid: Grid::default(),
        objects: ObjectIndex::default(),
        data,
        next: 1,
        upstairs: Vec::new(),
    };
    let mut ignore = NavChanges::default();
    w.walls((256, 0), (256, SIZE - 12), &mut ignore);
    let nav = NavGrid::build(&w.src());
    let (a, b) = (TilePos::new(200, 10, 0), TilePos::new(312, 10, 0));
    let (best, median, path) = time(|| nav.find_path(a, b).unwrap(), 5);
    println!(
        "around a {}-tile wall ({} tiles, cost {}, {} expanded): best {}, median {}",
        SIZE - 12,
        path.len(),
        nav.path_cost(&path).unwrap(),
        nav::last_search_expanded(),
        ms(best),
        ms(median)
    );
}

/// The same site with stairs up into every room that has an upper floor, so
/// upstairs is a scatter of islands joined to the ground only by stairs.
fn world_with_stairs() -> (World, Vec<(TilePos, TilePos)>) {
    let (mut w, _) = world();
    let mut ends = Vec::new();
    for (x, z, _, _) in w.upstairs.clone() {
        // Facing +Z two tiles in: entry (x + 2, z + 6, 0), landing (x + 2, z + 1, 1).
        let origin = TilePos::new(x + 2, z + 2, 0);
        for i in 0..4 {
            w.grid
                .set_floor(TilePos::new(x + 2, z + 2 + i, 1), FloorId::NONE);
        }
        // Clear anything standing at either end.
        let entry = TilePos::new(x + 2, z + 6, 0);
        let landing = TilePos::new(x + 2, z + 1, 1);
        let mut kept = ObjectIndex::default();
        for (entity, object) in w.objects.iter() {
            let rect = TileRect::from_corners(entry.offset(-1, -5), entry.offset(1, 1));
            if !object.tiles().any(|t| rect.contains(t)) {
                kept.insert(entity, object.clone());
            }
        }
        w.objects = kept;
        w.place_on("stairs", origin, 0);
        ends.push((entry, landing));
    }
    (w, ends)
}

#[test]
#[ignore = "timing; run in release with --ignored --nocapture"]
fn timings_through_stairs() {
    let (w, ends) = world_with_stairs();
    let (best, median, nav) = time(|| NavGrid::build(&w.src()), 5);
    println!(
        "with stairs: {} staircases, {} links; full build: best {}, median {}",
        ends.len(),
        nav.links().count(),
        ms(best),
        ms(median)
    );
    let walkable = |nav: &NavGrid, x, z| nav.nearest_walkable(TilePos::new(x, z, 0), 8).unwrap();
    let corner = walkable(&nav, 2, 2);
    // The upstairs room furthest from the corner, by way of its stairs.
    let (far_entry, far_landing) = *ends
        .iter()
        .filter(|(entry, landing)| nav.reachable(corner, *entry) && nav.can_step(*entry, *landing))
        .max_by_key(|(entry, _)| entry.x + entry.z)
        .unwrap();
    let top = far_landing.offset(3, 0);
    assert!(nav.is_walkable(top) && nav.reachable(corner, top));
    let (best, median, path) = time(|| nav.find_path(corner, far_entry).unwrap(), 9);
    println!(
        "corner to the foot of those stairs ({} tiles, cost {}, {} expanded): best {}, median {}",
        path.len(),
        nav.path_cost(&path).unwrap(),
        nav::last_search_expanded(),
        ms(best),
        ms(median)
    );
    let (best, median, path) = time(|| nav.find_path(corner, top).unwrap(), 9);
    assert!(path.tiles.windows(2).any(|p| p == [far_entry, far_landing]));
    println!(
        "corner to an upstairs room ({} tiles, cost {}, {} expanded): best {}, median {}",
        path.len(),
        nav.path_cost(&path).unwrap(),
        nav::last_search_expanded(),
        ms(best),
        ms(median)
    );
    // Between two upstairs rooms: down one flight, across, up another.
    let mut rng = Rng(9);
    let usable: Vec<_> = ends
        .iter()
        .filter(|(entry, landing)| nav.reachable(corner, *entry) && nav.can_step(*entry, *landing))
        .copied()
        .collect();
    let mut total = Duration::ZERO;
    let mut worst = Duration::ZERO;
    let mut expanded = 0;
    let mut most = 0;
    let mut count = 0u32;
    let mut field_checked = 0;
    while count < 40 {
        let a = usable[rng.below(usable.len() as i32) as usize].1;
        let b = usable[rng.below(usable.len() as i32) as usize].1;
        if (a.x - b.x).abs() + (a.z - b.z).abs() < 200 {
            continue;
        }
        let start = Instant::now();
        let path = nav.find_path(a, b).unwrap();
        let elapsed = start.elapsed();
        assert!(path.tiles.iter().any(|t| t.level == 0), "goes down and up");
        total += elapsed;
        worst = worst.max(elapsed);
        expanded += nav::last_search_expanded();
        most = most.max(nav::last_search_expanded());
        if field_checked < 3 {
            let field = FlowField::compute(&nav, &[b]);
            assert_eq!(
                field.distance(a),
                nav.path_cost(&path),
                "the route is shortest"
            );
            field_checked += 1;
        }
        count += 1;
    }
    println!(
        "40 routes between upstairs rooms >= 200 apart, down and up again ({} expanded on average, {} at most): mean {}, worst {}",
        expanded / count as usize,
        most,
        ms(total / count),
        ms(worst)
    );
    let (best, median, field) = time(|| FlowField::compute(&nav, &[top]), 5);
    assert_eq!(field.distance(corner), nav.path_cost(&path));
    println!(
        "flow field to an upstairs room ({} tiles reached): best {}, median {}",
        field.len(),
        ms(best),
        ms(median)
    );
    let (best, median, points) = time(|| nav.waypoints(&path), 9);
    println!(
        "waypoints for the upstairs route ({} -> {} points): best {}, median {}",
        path.len(),
        points.len(),
        ms(best),
        ms(median)
    );
}

/// What it costs to keep a set of shared flow fields current while the site
/// is being built on: one wall at a time, then every field fetched again.
/// Before, every change recomputed every field.
#[test]
#[ignore = "timing; run in release with --ignored --nocapture"]
fn timings_flow_field_upkeep() {
    let (mut w, ends) = world_with_stairs();
    let mut nav = NavGrid::build(&w.src());
    let mut rng = Rng(1234);
    let walkable = |nav: &NavGrid, x, z| nav.nearest_walkable(TilePos::new(x, z, 0), 8).unwrap();
    // Twelve goals on the ground, four in upstairs rooms.
    let mut goals: Vec<TilePos> = (0..12)
        .map(|_| walkable(&nav, rng.below(SIZE), rng.below(SIZE)))
        .collect();
    goals.extend(ends.iter().take(4).map(|(_, landing)| landing.offset(2, 0)));
    let mut fields = FlowFields::with_capacity(32);
    for &goal in &goals {
        fields.get(&nav, goal);
    }
    let mut repaired_time = Duration::ZERO;
    let mut recompute_time = Duration::ZERO;
    let mut worst_repair = Duration::ZERO;
    let mut repair_times = Vec::new();
    let mut recompute_times = Vec::new();
    let mut worst_field = Duration::ZERO;
    let mut worst_kind = "";
    let mut worst_reach = 0;
    let mut field_times = Vec::new();
    let mut untouched = 0u64;
    let changes_made = 40;
    let mut changes = NavChanges::default();
    for i in 0..changes_made {
        // Alternate a short wall run and a tank, anywhere on the ground.
        let (x, z) = (8 + rng.below(SIZE - 16), 8 + rng.below(SIZE - 16));
        if i % 2 == 0 {
            w.walls((x, z), (x + 3, z), &mut changes);
        } else {
            w.place("tank", x, z, 0);
            changes.tiles(TileRect::from_corners(
                TilePos::new(x, z, 0),
                TilePos::new(x + 2, z + 1, 0),
            ));
        }
        nav.update(&w.src(), &changes);
        changes.clear();
        let before = (fields.computed(), fields.repaired());
        let start = Instant::now();
        for &goal in &goals {
            let one = Instant::now();
            let computed = fields.computed();
            let field = fields.get(&nav, goal);
            let took = one.elapsed();
            if took > worst_field {
                worst_field = took;
                worst_kind = if fields.computed() > computed {
                    "recomputed"
                } else {
                    "repaired"
                };
                worst_reach = field.len();
            }
        }
        let elapsed = start.elapsed();
        repaired_time += elapsed;
        worst_repair = worst_repair.max(elapsed);
        repair_times.push(elapsed);
        let (computed, repaired) = (fields.computed() - before.0, fields.repaired() - before.1);
        untouched += goals.len() as u64 - computed - repaired;
        // The old behaviour: every field computed again.
        let start = Instant::now();
        for &goal in &goals {
            let one = Instant::now();
            std::hint::black_box(FlowField::compute(&nav, &[goal]));
            field_times.push(one.elapsed());
        }
        recompute_time += start.elapsed();
        recompute_times.push(start.elapsed());
    }
    // The fields are what a fresh compute gives.
    for &goal in &goals {
        let field = fields.get(&nav, goal);
        let fresh = FlowField::compute(&nav, &[goal]);
        assert_eq!(field.len(), fresh.len());
        for _ in 0..500 {
            let tile = TilePos::new(rng.below(SIZE), rng.below(SIZE), 0);
            assert_eq!(field.distance(tile), fresh.distance(tile));
        }
    }
    let n = changes_made as u32;
    println!(
        "{} fields kept current over {} changes: {} recomputed, {} repaired, {} untouched",
        goals.len(),
        changes_made,
        fields.computed() - goals.len() as u64,
        fields.repaired(),
        untouched
    );
    repair_times.sort();
    recompute_times.sort();
    field_times.sort();
    println!(
        "one field: worst fetch {} ({worst_kind}, {worst_reach} tiles), median compute {}",
        ms(worst_field),
        ms(field_times[field_times.len() / 2])
    );
    println!(
        "per change, all fields: repair mean {}, median {}, worst {}; recompute every field mean {}, median {}",
        ms(repaired_time / n),
        ms(repair_times[repair_times.len() / 2]),
        ms(worst_repair),
        ms(recompute_time / n),
        ms(recompute_times[recompute_times.len() / 2])
    );
}

const DOOR: WallId = WallId(2);

/// A concourse along the middle of the site with 60 bays off it, 30 a side,
/// each walled in with one doorway onto the concourse and some furniture.
/// Returns the world and, per bay, a tile inside and its doorway edge.
fn concourse() -> (World, Vec<(TilePos, Edge)>) {
    let data = data();
    let mut w = World {
        site: Site::from_map(&data.maps[0]),
        grid: Grid::default(),
        objects: ObjectIndex::default(),
        data,
        next: 1,
        upstairs: Vec::new(),
    };
    let mut ignore = NavChanges::default();
    let mut rng = Rng(0xd00d);
    let (z0, z1) = (250, 260); // the concourse, between these grid lines
    let mut bays = Vec::new();
    for i in 0..30 {
        let x = 16 + i * 16;
        for (north, za, zb) in [(true, z0 - 14, z0), (false, z1, z1 + 14)] {
            w.walls((x, za), (x + 14, za), &mut ignore);
            w.walls((x, zb), (x + 14, zb), &mut ignore);
            w.walls((x, za), (x, zb), &mut ignore);
            w.walls((x + 14, za), (x + 14, zb), &mut ignore);
            // The doorway faces the concourse.
            let door_x = x + 2 + rng.below(10);
            let door = Edge::new(door_x, if north { zb } else { za }, 0, EdgeAxis::X);
            w.grid.set_wall(door, DOOR);
            // Furniture along the back, clear of the doorway.
            for k in 0..5 {
                let fz = if north { za + 1 } else { zb - 3 };
                w.place("tank", x + 1 + k * 3 - (k == 4) as i32, fz, 0);
            }
            let inside = TilePos::new(x + 7, (za + zb) / 2, 0);
            bays.push((inside, door));
        }
    }
    (w, bays)
}

#[test]
#[ignore = "timing; run in release with --ignored --nocapture"]
fn timings_on_a_concourse_of_doorways() {
    let (mut w, bays) = concourse();
    let (best, median, mut nav) = time(|| NavGrid::build(&w.src()), 5);
    println!(
        "concourse: {} bays behind doorways, {} objects; full build: best {}, median {}",
        bays.len(),
        w.objects.len(),
        ms(best),
        ms(median)
    );
    let start = TilePos::new(4, 255, 0);
    for &(inside, _) in &bays {
        assert!(nav.reaches_outdoors(inside), "every bay is open");
    }
    // From the west end of the concourse into every bay.
    let mut total = Duration::ZERO;
    let mut worst = Duration::ZERO;
    let mut expanded = 0;
    for &(inside, door) in &bays {
        let begin = Instant::now();
        let path = nav.find_path(start, inside).unwrap();
        let took = begin.elapsed();
        total += took;
        worst = worst.max(took);
        expanded += nav::last_search_expanded();
        let [a, b] = door.tiles();
        assert!(path.tiles.windows(2).any(|p| p == [a, b] || p == [b, a]), "through the doorway");
    }
    println!(
        "find_path from the concourse's end into each bay ({} expanded on average): mean {}, worst {}",
        expanded / bays.len(),
        ms(total / bays.len() as u32),
        ms(worst)
    );
    // Bay to bay, across and along the concourse.
    let (a, b) = (bays[0].0, bays[bays.len() - 1].0);
    let (best, median, path) = time(|| nav.find_path(a, b).unwrap(), 9);
    println!(
        "bay to the far bay ({} tiles, {} expanded): best {}, median {}",
        path.len(),
        nav::last_search_expanded(),
        ms(best),
        ms(median)
    );
    let (best, median, points) = time(|| nav.waypoints(&path), 9);
    for pair in points.windows(2) {
        assert!(nav.clear_line(pair[0], pair[1]));
    }
    println!(
        "waypoints for it ({} -> {} points): best {}, median {}",
        path.len(),
        points.len(),
        ms(best),
        ms(median)
    );
    // The nearest of every bay, as for "any free toilet".
    let goals: Vec<TilePos> = bays.iter().map(|(inside, _)| *inside).collect();
    let (best, median, field) = time(|| FlowField::compute(&nav, &goals), 5);
    println!(
        "flow field to the nearest of the 60 bays ({} tiles reached): best {}, median {}",
        field.len(),
        ms(best),
        ms(median)
    );
    // Walling doorways up and opening them again, with fields kept current.
    let mut fields = FlowFields::with_capacity(32);
    let watched: Vec<TilePos> = goals.iter().step_by(6).copied().collect();
    for &goal in &watched {
        fields.get(&nav, goal);
    }
    let any_before = fields.get_any(&nav, &goals);
    assert_eq!(any_before.len(), field.len());
    let mut changes = NavChanges::default();
    let mut update_times = Vec::new();
    let mut upkeep_times = Vec::new();
    let mut splits = 0;
    for &(_, door) in bays.iter().step_by(3) {
        for wall in [WallId(1), DOOR] {
            w.grid.set_wall(door, wall);
            changes.chunk(door.owner_tile().chunk());
            let before = nav.connectivity();
            let begin = Instant::now();
            nav.update(&w.src(), &changes);
            update_times.push(begin.elapsed());
            changes.clear();
            if nav.connectivity().split != before.split {
                splits += 1;
            }
            let begin = Instant::now();
            for &goal in &watched {
                fields.get(&nav, goal);
            }
            fields.get_any(&nav, &goals);
            upkeep_times.push(begin.elapsed());
        }
    }
    update_times.sort();
    upkeep_times.sort();
    println!(
        "doorway walled up or opened again ({} swaps, {} splits): update median {}, worst {}; \
         {} fields kept current: median {}, worst {}",
        update_times.len(),
        splits,
        ms(update_times[update_times.len() / 2]),
        ms(*update_times.last().unwrap()),
        watched.len() + 1,
        ms(upkeep_times[upkeep_times.len() / 2]),
        ms(*upkeep_times.last().unwrap())
    );
    assert_eq!(splits, update_times.len() / 2, "every walling-up cuts a bay off");
    // The fields kept current are what a fresh compute gives.
    let fresh = FlowField::compute(&nav, &goals);
    let kept = fields.get_any(&nav, &goals);
    assert_eq!(kept.len(), fresh.len());
    let mut rng = Rng(3);
    for _ in 0..2000 {
        let tile = TilePos::new(rng.below(SIZE), 230 + rng.below(50), 0);
        assert_eq!(kept.distance(tile), fresh.distance(tile), "{tile:?}");
    }
}

/// The same site with an upper floor and two flights of stairs in every
/// room, so the heuristic between levels has hundreds of links to weigh.
#[test]
#[ignore = "timing; run in release with --ignored --nocapture"]
fn timings_with_hundreds_of_staircases() {
    let (mut w, _) = world();
    let mut rng = Rng(77);
    let mut ends = Vec::new();
    // A second pass of rooms, all with floor upstairs and two flights.
    for _ in 0..1000 {
        let (x, z) = (4 + rng.below(SIZE - 40), 4 + rng.below(SIZE - 40));
        let (rw, rd) = (10 + rng.below(16), 10 + rng.below(16));
        let rect = TileRect::from_corners(
            TilePos::new(x, z, 1),
            TilePos::new(x + rw - 1, z + rd - 1, 1),
        );
        if w.upstairs.iter().any(|&(ux, uz, uw, ud)| {
            x < ux + uw + 2 && ux < x + rw + 2 && z < uz + ud + 2 && uz < z + rd + 2
        }) {
            continue;
        }
        for tile in rect.tiles() {
            w.grid.set_floor(tile, FloorId(1));
        }
        w.upstairs.push((x, z, rw, rd));
        for (sx, turns) in [(x + 2, 0u8), (x + rw - 3, 0u8)] {
            let origin = TilePos::new(sx, z + 2, 0);
            for i in 0..4 {
                w.grid.set_floor(TilePos::new(sx, z + 2 + i, 1), FloorId::NONE);
            }
            let entry = TilePos::new(sx, z + 6, 0);
            let mut kept = ObjectIndex::default();
            for (entity, object) in w.objects.iter() {
                let clear = TileRect::from_corners(entry.offset(-1, -5), entry.offset(1, 1));
                if !object.tiles().any(|t| clear.contains(t)) {
                    kept.insert(entity, object.clone());
                }
            }
            w.objects = kept;
            for i in 0..5 {
                for edge in TilePos::new(sx, z + 2 + i, 0).edges() {
                    w.grid.set_wall(edge, WallId::NONE);
                }
            }
            w.place_on("stairs", origin, turns);
            ends.push((entry, TilePos::new(sx, z + 1, 1)));
        }
    }
    let nav = NavGrid::build(&w.src());
    let links = nav.links().count();
    println!("{} links between levels", links);
    assert!(links > 200);
    let usable: Vec<(TilePos, TilePos)> = ends
        .iter()
        .filter(|(entry, landing)| nav.can_step(*entry, *landing))
        .copied()
        .collect();
    let mut rng = Rng(5);
    let mut total = Duration::ZERO;
    let mut worst = Duration::ZERO;
    let mut expanded = 0;
    let mut count = 0u32;
    let mut checked = 0;
    while count < 40 {
        let a = usable[rng.below(usable.len() as i32) as usize].1;
        let b = usable[rng.below(usable.len() as i32) as usize].1;
        if (a.x - b.x).abs() + (a.z - b.z).abs() < 200 || !nav.reachable(a, b) {
            continue;
        }
        let begin = Instant::now();
        let path = nav.find_path(a, b).unwrap();
        let took = begin.elapsed();
        total += took;
        worst = worst.max(took);
        expanded += nav::last_search_expanded();
        if checked < 3 {
            let field = FlowField::compute(&nav, &[b]);
            assert_eq!(field.distance(a), nav.path_cost(&path), "the route is shortest");
            checked += 1;
        }
        count += 1;
    }
    println!(
        "40 routes between upstairs rooms >= 200 apart with {links} links ({} expanded on average): mean {}, worst {}",
        expanded / count as usize,
        ms(total / count),
        ms(worst)
    );
}
