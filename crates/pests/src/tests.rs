//! Pests in a small headless app: the real grid, objects, fields and job
//! board, with stock and bins put on objects by hand so no other area crate
//! is needed.
//!
//! The objects, goods and pest are the tests' own ([`OBJECTS`], [`GOODS`],
//! [`PEST`]), so retuning the shipped data does not change what these tests
//! see. Quantities they check are worked out from the fixture.

use super::*;
use bevy::ecs::message::Messages;
use protocol::build::{BuildCommand, FloorId, PlacedObject};
use protocol::coords::Rotation;
use protocol::economy::StockSlot;
use protocol::pests::PestDef;
use protocol::research::Effect;
use protocol::rooms::RoomCommand;

/// A shelf of three goods, a bin, a crate that hides things, and a trap.
const OBJECTS: &str = r#"[
    (id: "shelf", name: "Shelf", category: props, footprint: (1, 1), cost: 0,
     stocks: [(good: "fizz", capacity: 12), (good: "pop", capacity: 12),
              (good: "chips", capacity: 12)]),
    (id: "bin", name: "Bin", category: props, footprint: (1, 1), cost: 0, kind: bin),
    (id: "crate", name: "Crate", category: props, footprint: (2, 1), cost: 0),
    (id: "trap", name: "Trap", category: props, footprint: (1, 1), cost: 0,
     blocks_movement: false, kind: pest_trap),
]"#;

const GOODS: &str = r#"[
    (id: "fizz", name: "Fizz", kind: Drink, unit: "can",
     wholesale: 1.00, fair_price: 2.50, default_price: 2.40),
    (id: "pop", name: "Pop", kind: Drink, unit: "can",
     wholesale: 0.80, fair_price: 2.00, default_price: 1.90),
    (id: "chips", name: "Chips", kind: Food, unit: "bag",
     wholesale: 1.50, fair_price: 3.00, default_price: 2.90),
]"#;

/// The scuttler's numbers when these tests were written.
const PEST: &str = r#"(
    id: "nibbler", name: "Nibbler", model: "nibbler",
    food: scavenger(radius: 4, grime: 0.01, grime_floor: 40, litter: 1.0,
        bin_overfull: 0.75, bin: 10.0, stock: 0.1, stock_cap: 2.0, eats: [Food, Drink],
        food_room: 1.5),
    arrival: breeds(food: 25.0, hours: 6.0, chance_per_hour: 0.25, population: 3),
    growth: (food_per_critter: 1.0, per_day: 1.5, starve_per_day: 0.8, max_population: 120),
    spread: (population: 25, chance_per_hour: 0.06, radius: 10, spacing: 5, share: 0.2),
    damage: [
        eats_stock(reach: 5, per_critter_per_day: 0.75),
        fouls(radius: 1, grime_per_critter_per_day: 2.0),
        chews(reach: 3, wear_per_critter_per_day: 0.3),
    ],
    discovery: (radius: 2.5, population: 20),
    control: (clear_work: 60, reseed_chance: 0.5, survivors: 0.15,
        trap: (radius: 5, growth: 0.4, catch_per_day: 4.0, arrival: 0.2)),
)"#;

fn app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        content::ContentPlugin::default(),
        net::NetPlugin::default(),
        clock::ClockPlugin,
        grid::GridPlugin::default(),
        build::BuildPlugin,
        nav::NavPlugin,
        fields::FieldsPlugin,
        jobs::JobsPlugin,
        rooms::RoomsPlugin,
        PestsPlugin,
    ));
    {
        let mut data = app.world_mut().resource_mut::<GameData>();
        data.objects = ron::from_str(OBJECTS).unwrap();
        data.goods = ron::from_str(GOODS).unwrap();
        data.pests = vec![ron::from_str(PEST).unwrap()];
    }
    app.finish();
    app.cleanup();
    app.update();
    app
}

fn ticks(app: &mut App, n: u64) {
    for _ in 0..n {
        app.world_mut().run_schedule(FixedUpdate);
    }
}

fn hours(app: &mut App, n: u64) {
    ticks(app, n * tuning::HOUR_TICKS);
}

fn now(app: &App) -> u64 {
    app.world().resource::<GameClock>().tick
}

/// The fixture pest, to read or retune.
fn pest(app: &mut App) -> Mut<'_, PestDef> {
    let data = app.world_mut().resource_mut::<GameData>();
    Mut::map_unchanged(data, |data| &mut data.pests[0])
}

/// Arrival, spread and re-seeding always happen when allowed.
fn sure_things(app: &mut App) {
    let mut def = pest(app);
    let PestArrival::Breeds {
        chance_per_hour, ..
    } = &mut def.arrival;
    *chance_per_hour = 1.0;
    def.spread.chance_per_hour = 1.0;
    def.control.reseed_chance = 1.0;
}

/// Places an object without going through build commands.
fn place(app: &mut App, def: &str, x: i32, z: i32, turns: u8) -> Entity {
    let size = {
        let data = app.world().resource::<GameData>();
        data.object(def).unwrap().footprint()
    };
    let rotation = Rotation::quarter_turns(turns);
    let object = PlacedObject {
        def: def.into(),
        origin: TilePos::new(x, z, 0),
        rotation,
        size: size.rotated(rotation),
        layer: ObjectLayer::Standard,
        owner: None,
    };
    app.world_mut().spawn((object, Replicated)).id()
}

/// A shelf with `units` of each of its three goods.
fn cabinet(app: &mut App, x: i32, z: i32, units: u32) -> Entity {
    let entity = place(app, "shelf", x, z, 0);
    let slots = ["fizz", "pop", "chips"]
        .into_iter()
        .map(|good| StockSlot {
            good: good.into(),
            units,
            capacity: 12.max(units),
            price: Money::credits(2),
            auto_restock: false,
            incoming: 0,
            due: None,
            cannot_afford: false,
            next_good: None,
        })
        .collect();
    app.world_mut().entity_mut(entity).insert(Stock { slots });
    entity
}

fn shelf_units(app: &App, entity: Entity) -> u32 {
    app.world()
        .get::<Stock>(entity)
        .unwrap()
        .slots
        .iter()
        .map(|slot| slot.units)
        .sum()
}

fn nests(app: &mut App) -> Vec<(Entity, Nest, Colony)> {
    let mut query = app.world_mut().query::<(Entity, &Nest, &Colony)>();
    let mut found: Vec<_> = query
        .iter(app.world())
        .map(|(entity, nest, colony)| (entity, nest.clone(), colony.clone()))
        .collect();
    found.sort_by_key(|(entity, ..)| *entity);
    found
}

fn spawn_nest(app: &mut App, tile: TilePos, population: f32) -> Entity {
    let now = now(app);
    let def = pest(app).clone();
    app.world_mut()
        .spawn((new_nest(&def, tile, population, now), Replicated))
        .id()
}

/// Grime and litter on every tile of `rect`.
fn mess(app: &mut App, rect: TileRect, grime: u8, litter: u8) {
    let mut fields = app.world_mut().resource_mut::<Fields>();
    for tile in rect.tiles() {
        fields.set(FieldKind::Grime, tile, grime);
        fields.set(FieldKind::Litter, tile, litter);
    }
}

fn clean(app: &mut App) {
    let mut fields = app.world_mut().resource_mut::<Fields>();
    for kind in FieldKind::ALL {
        let keys = fields.chunk_keys(kind);
        for key in keys {
            let origin = key.origin();
            fields.clear_rect(
                kind,
                TileRect::from_corners(origin, origin.offset(CHUNK - 1, CHUNK - 1)),
            );
        }
    }
}

const CHUNK: i32 = protocol::coords::CHUNK_SIZE;

fn rect(x0: i32, z0: i32, x1: i32, z1: i32) -> TileRect {
    TileRect::from_corners(TilePos::new(x0, z0, 0), TilePos::new(x1, z1, 0))
}

fn report(app: &App) -> PestReport {
    app.world().resource::<PestReport>().clone()
}

// ---------------------------------------------------------------------------

#[test]
fn food_is_measured_around_the_nest() {
    let mut app = app();
    let tile = TilePos::new(20, 20, 0);
    let nest = spawn_nest(&mut app, tile, 3.0);
    // 10 tiles at grime 140 (100 above the floor of 40 each, at 0.01) is
    // 10 food; 3 pieces of litter is 3; a full bin is 10; a full shelf
    // holds 36 units, capped at 2. Mess outside the radius of 4
    // does not count.
    mess(&mut app, rect(16, 16, 25, 16), 140, 0);
    app.world_mut()
        .resource_mut::<Fields>()
        .set(FieldKind::Litter, TilePos::new(21, 21, 0), 3);
    mess(&mut app, rect(40, 40, 45, 45), 255, 9);
    let bin = place(&mut app, "bin", 22, 20, 0);
    app.world_mut().entity_mut(bin).insert(Bin {
        fill: 20,
        capacity: 20,
    });
    cabinet(&mut app, 18, 22, 12);
    ticks(&mut app, tuning::UPDATE_TICKS);
    let colony = app.world().get::<Colony>(nest).unwrap();
    // The row at z = 16 is 4 away: x from 16 to 24 is in reach, 25 is not.
    assert!(
        (colony.food - (9.0 + 3.0 + 10.0 + 2.0)).abs() < 0.01,
        "food {}",
        colony.food
    );
}

#[test]
fn a_clean_map_gets_no_nests() {
    let mut app = app();
    sure_things(&mut app);
    // A stocked stop with an empty bin and light dust everywhere.
    cabinet(&mut app, 30, 30, 12);
    cabinet(&mut app, 31, 30, 12);
    place(&mut app, "bin", 33, 30, 0);
    mess(&mut app, rect(25, 25, 40, 40), 35, 0);
    hours(&mut app, 72);
    assert!(nests(&mut app).is_empty());
    assert_eq!(report(&app).nests, 0);
}

#[test]
fn nests_arrive_only_after_sustained_food() {
    let mut app = app();
    sure_things(&mut app);
    let PestArrival::Breeds { hours: needed, .. } = pest(&mut app).arrival;
    let needed = needed as u64;
    let area = rect(60, 60, 68, 68);
    mess(&mut app, area, 200, 1);
    // A wall corner to shelter in.
    place(&mut app, "crate", 66, 66, 0);

    // Not long enough: cleaned up an hour before it would breed.
    hours(&mut app, needed - 1);
    assert!(nests(&mut app).is_empty());
    clean(&mut app);
    hours(&mut app, 2);
    assert!(nests(&mut app).is_empty(), "cleaning reset the count");

    // Long enough.
    mess(&mut app, area, 200, 1);
    hours(&mut app, needed - 1);
    assert!(nests(&mut app).is_empty());
    hours(&mut app, 1);
    let found = nests(&mut app);
    assert_eq!(found.len(), 1, "{found:?}");
    let (_, nest, colony) = &found[0];
    assert!(!nest.discovered);
    assert_eq!(nest.pest, "nibbler");
    assert!(colony.population >= 1.0);
    assert!(area.contains(nest.tile) || reach_to(nest.tile, area).unwrap() <= 4);
}

#[test]
fn nests_sit_in_sheltered_spots() {
    let mut app = app();
    // A room corner, a bin, and a cabinet facing +Z.
    {
        use protocol::build::WallId;
        let mut grid = app.world_mut().resource_mut::<Grid>();
        let corner = TilePos::new(10, 10, 0);
        grid.set_wall(corner.north_edge(), WallId(1));
        grid.set_wall(corner.west_edge(), WallId(1));
        grid.set_wall(TilePos::new(30, 10, 0).north_edge(), WallId(1));
    }
    let cab = place(&mut app, "shelf", 20, 20, 0);
    place(&mut app, "bin", 40, 40, 0);
    let world = app.world();
    let ctx = SiteContext {
        grid: world.resource::<Grid>(),
        site: world.resource::<Site>(),
        index: world.resource::<ObjectIndex>(),
        data: world.resource::<GameData>(),
        food: FoodRooms::none(),
    };
    let corner = shelter(&ctx, TilePos::new(10, 10, 0)).unwrap();
    let wall = shelter(&ctx, TilePos::new(30, 10, 0)).unwrap();
    let bin = shelter(&ctx, TilePos::new(41, 40, 0)).unwrap();
    let behind = shelter(&ctx, TilePos::new(20, 19, 0)).unwrap();
    assert!(corner > wall && wall > 0);
    assert!(bin > behind && behind > 0);
    // The open floor, the cabinet's own tile and the spot in front of it,
    // where customers stand, are never nest sites.
    assert_eq!(shelter(&ctx, TilePos::new(50, 50, 0)), None);
    assert_eq!(shelter(&ctx, TilePos::new(20, 20, 0)), None);
    assert_eq!(shelter(&ctx, TilePos::new(20, 21, 0)), None);
    assert!(in_front_of(
        TilePos::new(20, 21, 0),
        ctx.index.get(cab).unwrap()
    ));
    assert_eq!(shelter(&ctx, TilePos::new(-1, 5, 0)), None, "off the site");

    // The best site in an area is the corner; with the corner taken, the
    // next nest keeps its distance.
    let fields = world.resource::<Fields>();
    let area = rect(5, 5, 15, 15);
    let centre = TilePos::new(10, 10, 0);
    assert_eq!(
        best_site(&ctx, fields, area, centre, &[], 3),
        Some(TilePos::new(10, 10, 0))
    );
    let next = best_site(&ctx, fields, rect(5, 5, 35, 15), centre, &[centre], 5).unwrap();
    assert!((next.x - 10).abs().max((next.z - 10).abs()) >= 5);
    assert_eq!(
        best_site(&ctx, fields, rect(50, 50, 55, 55), centre, &[], 3),
        None
    );
}

#[test]
fn populations_grow_on_food_and_starve_without() {
    let mut app = app();
    let tile = TilePos::new(30, 30, 0);
    let nest = spawn_nest(&mut app, tile, 3.0);
    mess(&mut app, rect(26, 26, 34, 34), 120, 0);
    // 81 tiles at 80 above the floor: about 65 critters' worth.
    let mut curve = Vec::new();
    for _ in 0..4 {
        hours(&mut app, 24);
        curve.push(app.world().get::<Colony>(nest).unwrap().population);
    }
    eprintln!("growth by day: {curve:?}");
    assert!(curve.windows(2).all(|w| w[1] > w[0]), "{curve:?}");
    assert!(
        curve[0] > 8.0 && curve[3] > 45.0 && curve[3] < 66.0,
        "{curve:?}"
    );
    let shown = app.world().get::<Nest>(nest).unwrap().population;
    assert_eq!(shown, curve[3].round() as u16);

    // Cleaned up, it starves and dies out.
    clean(&mut app);
    let mut days = 0;
    while app.world().get_entity(nest).is_ok() {
        hours(&mut app, 24);
        days += 1;
        assert!(days <= 10, "dies out within ten days");
    }
    eprintln!("starved out in {days} days");
    assert!(days >= 2, "but not at once");
}

#[test]
fn nests_are_discovered_by_passers_by_or_size() {
    let mut app = app();
    let quiet = spawn_nest(&mut app, TilePos::new(10, 10, 0), 3.0);
    let seen = spawn_nest(&mut app, TilePos::new(30, 30, 0), 3.0);
    let big = spawn_nest(&mut app, TilePos::new(50, 50, 0), 30.0);
    // Someone walks by the second, far from the first.
    app.world_mut().spawn(PeonMotion {
        pos: Vec3::new(31.8, 0.0, 30.5),
        ..default()
    });
    ticks(&mut app, tuning::UPDATE_TICKS);
    let discovered = |app: &App, e: Entity| app.world().get::<Nest>(e).unwrap().discovered;
    assert!(!discovered(&app, quiet));
    assert!(discovered(&app, seen));
    assert!(discovered(&app, big));
    assert_eq!(report(&app).discovered, 2);
    assert_eq!(report(&app).nests, 3);
}

#[test]
fn nests_eat_stock_and_count_it() {
    let mut app = app();
    // Shelves too full to run dry in a day.
    let shelf = cabinet(&mut app, 30, 30, 30);
    let far = cabinet(&mut app, 50, 30, 30);
    let nest = spawn_nest(&mut app, TilePos::new(31, 29, 0), 40.0);
    // Food enough to hold 40 critters about steady.
    mess(&mut app, rect(27, 25, 35, 33), 95, 0);
    hours(&mut app, 24);
    let colony = app.world().get::<Colony>(nest).unwrap().clone();
    let eaten = 90 - shelf_units(&app, shelf);
    let PestDamage::EatsStock {
        per_critter_per_day,
        ..
    } = pest(&mut app).damage[0]
    else {
        panic!("the fixture eats stock first");
    };
    // The appetite times the critters, averaged over the day.
    let expected = per_critter_per_day * (40.0 + colony.population) / 2.0;
    eprintln!(
        "{eaten} units eaten by {:.1} critters in a day, {expected:.1} expected",
        colony.population
    );
    assert!(
        (eaten as f32 - expected).abs() <= expected * 0.1 + 1.0,
        "{eaten} eaten, {expected:.1} expected"
    );
    assert_eq!(shelf_units(&app, far), 90, "out of reach");
    let report = report(&app);
    assert_eq!(report.stock_eaten_all_time, eaten);
    let messages = app.world().resource::<Messages<StockEaten>>();
    let data = app.world().resource::<GameData>();
    let mut cursor = messages.get_cursor();
    let (mut units, mut value) = (0, Money::ZERO);
    for bite in cursor.read(messages) {
        assert_eq!(bite.object, shelf);
        units += bite.units;
        value += data.good(&bite.good).unwrap().wholesale.times(bite.units);
    }
    assert_eq!(units, eaten);
    // Valued at what the port paid for them.
    assert_eq!(report.value_eaten_all_time, value);
    assert!(value > Money::ZERO);
    // Yesterday's page turns at midnight.
    hours(&mut app, 24);
    let report = app.world().resource::<PestReport>();
    assert!(report.stock_eaten_yesterday > 0);
    assert!(report.stock_eaten_today < report.stock_eaten_all_time);

    // With the shelves bare there is nothing to eat and no debt piles up.
    for slot in &mut app.world_mut().get_mut::<Stock>(shelf).unwrap().slots {
        slot.units = 0;
    }
    hours(&mut app, 24);
    for slot in &mut app.world_mut().get_mut::<Stock>(shelf).unwrap().slots {
        slot.units = 12;
    }
    ticks(&mut app, tuning::UPDATE_TICKS);
    assert!(shelf_units(&app, shelf) >= 35);
}

#[test]
fn nests_foul_tiles_and_chew_cables() {
    let mut app = app();
    let shelf = cabinet(&mut app, 30, 30, 0);
    app.world_mut()
        .entity_mut(shelf)
        .insert(Condition::default());
    let tile = TilePos::new(31, 29, 0);
    spawn_nest(&mut app, tile, 30.0);
    mess(&mut app, rect(26, 24, 36, 34), 80, 0);
    let before = app
        .world()
        .resource::<Fields>()
        .sum_in(FieldKind::Grime, around(tile, 1));
    hours(&mut app, 24);
    let after = app
        .world()
        .resource::<Fields>()
        .sum_in(FieldKind::Grime, around(tile, 1));
    assert!(after > before + 30, "fouled: {before} to {after}");
    let messages = app.world().resource::<Messages<WearDamage>>();
    let mut cursor = messages.get_cursor();
    let milli: u32 = cursor
        .read(messages)
        .filter(|hit| hit.object == shelf)
        .map(|hit| hit.milli)
        .sum();
    // 0.3 wear a critter a day for 30 critters.
    assert!((7000..11000).contains(&milli), "{milli} milli");
}

#[test]
fn traps_hold_nests_down() {
    let run = |trap: bool| {
        let mut app = app();
        let tile = TilePos::new(30, 30, 0);
        let nest = spawn_nest(&mut app, tile, 3.0);
        mess(&mut app, rect(26, 26, 34, 34), 120, 0);
        if trap {
            place(&mut app, "trap", 33, 33, 0);
        }
        hours(&mut app, 72);
        app.world()
            .get::<Colony>(nest)
            .map_or(0.0, |colony| colony.population)
    };
    let free = run(false);
    let trapped = run(true);
    eprintln!("after three days: {free:.1} free, {trapped:.1} near a trap");
    assert!(trapped < free * 0.5, "{trapped} vs {free}");
}

#[test]
fn traps_make_arrival_less_likely() {
    // Arrival at half chance an hour, with and without a trap, counted over
    // many separate hotspots.
    let run = |trap: bool| {
        let mut app = app();
        {
            let mut def = pest(&mut app);
            let PestArrival::Breeds {
                chance_per_hour, ..
            } = &mut def.arrival;
            *chance_per_hour = 0.5;
        }
        for i in 0..6 {
            let x = 20 + i * 25;
            mess(&mut app, rect(x, 20, x + 6, 26), 200, 1);
            place(&mut app, "crate", x + 3, 23, 0);
            if trap {
                place(&mut app, "trap", x + 3, 21, 0);
            }
        }
        hours(&mut app, 8);
        nests(&mut app).len()
    };
    let free = run(false);
    let trapped = run(true);
    eprintln!("nests in 8 hours: {free} free, {trapped} trapped");
    assert!(free >= 4 && trapped < free, "{trapped} vs {free}");
}

#[test]
fn discovered_nests_post_one_clear_job_and_clearing_removes_them() {
    let mut app = app();
    sure_things(&mut app);
    let tile = TilePos::new(30, 30, 0);
    let nest = spawn_nest(&mut app, tile, 30.0);
    ticks(&mut app, tuning::UPDATE_TICKS * 4);
    let board = app.world().resource::<JobBoard>();
    let id = board.open_job(JobKind::ClearNest, tile).expect("a job");
    assert_eq!(board.len(), 1, "posted once");
    let job = board.job(id).unwrap();
    assert_eq!(job.spec.object, Some(nest));
    assert!(job.spec.priority > tuning::CLEAR_PRIORITY);
    assert_eq!(app.world().get::<Colony>(nest).unwrap().job, Some(id));

    // Done with no food around: the nest is gone for good.
    app.world_mut().resource_mut::<JobBoard>().complete(id);
    ticks(&mut app, 2);
    assert!(app.world().get_entity(nest).is_err());
    hours(&mut app, 2);
    assert!(nests(&mut app).is_empty());
    assert_eq!(report(&app).nests_cleared, 1);
}

#[test]
fn survivors_reseed_while_the_food_is_there() {
    let mut app = app();
    sure_things(&mut app);
    let tile = TilePos::new(30, 30, 0);
    mess(&mut app, rect(24, 24, 36, 36), 200, 1);
    place(&mut app, "crate", 32, 32, 0);
    let nest = spawn_nest(&mut app, tile, 40.0);
    ticks(&mut app, tuning::UPDATE_TICKS);
    let id = app.world().get::<Colony>(nest).unwrap().job.unwrap();
    app.world_mut().resource_mut::<JobBoard>().complete(id);
    ticks(&mut app, 2);
    let found = nests(&mut app);
    assert_eq!(found.len(), 1, "survivors moved: {found:?}");
    let (survivor, nest_now, colony) = &found[0];
    assert_ne!(*survivor, nest);
    assert!(!nest_now.discovered, "and hid again");
    // 15% of 40 is 6.
    assert!(
        (5.0..7.5).contains(&colony.population),
        "{}",
        colony.population
    );
    assert!(reach_to(nest_now.tile, around(tile, 10)).is_some_and(|d| d == 0));
    // The old job is not posted again.
    let board = app.world().resource::<JobBoard>();
    assert!(board.open_job(JobKind::ClearNest, tile).is_none());
}

#[test]
fn big_nests_seed_another() {
    let mut app = app();
    sure_things(&mut app);
    let tile = TilePos::new(30, 30, 0);
    mess(&mut app, rect(20, 20, 40, 40), 200, 1);
    place(&mut app, "crate", 36, 33, 0);
    place(&mut app, "crate", 24, 26, 0);
    let parent = spawn_nest(&mut app, tile, 50.0);
    // Below the spreading size nothing happens; this one is above it.
    hours(&mut app, 1);
    let found = nests(&mut app);
    assert!(found.len() >= 2, "{found:?}");
    let child = found.iter().find(|(entity, ..)| *entity != parent).unwrap();
    let spread = pest(&mut app).spread.clone();
    let distance = (child.1.tile.x - tile.x)
        .abs()
        .max((child.1.tile.z - tile.z).abs());
    assert!(distance >= spread.spacing && distance <= spread.radius);
    // The child took its share from the parent.
    let parent_pop = app.world().get::<Colony>(parent).unwrap().population;
    assert!(parent_pop < 50.0);
    assert!((child.2.population - 50.0 * spread.share).abs() < 3.0);
}

#[test]
fn nests_built_over_move_out() {
    let mut app = app();
    let tile = TilePos::new(30, 30, 0);
    let nest = spawn_nest(&mut app, tile, 30.0);
    ticks(&mut app, tuning::UPDATE_TICKS);
    let id = app.world().get::<Colony>(nest).unwrap().job.unwrap();
    // A crate beside it gives the critters somewhere to go.
    place(&mut app, "crate", 32, 30, 0);
    place(&mut app, "shelf", 30, 30, 2);
    ticks(&mut app, tuning::UPDATE_TICKS);
    let moved = app.world().get::<Nest>(nest).unwrap().tile;
    assert_ne!(moved, tile);
    assert!(
        app.world()
            .resource::<ObjectIndex>()
            .top_at(moved)
            .is_none()
    );
    // Its job follows it.
    let board = app.world().resource::<JobBoard>();
    assert_eq!(board.state(id), Some(JobState::Cancelled));
    let new = app.world().get::<Colony>(nest).unwrap().job.unwrap();
    assert_eq!(board.job(new).unwrap().spec.tile, moved);
}

/// The shipped data, which the other tests do not use.
#[test]
fn pests_data_loads() {
    let root = content::find_assets_root().unwrap();
    let data = content::load_game_data(&root).unwrap();
    let def = data.pest("scuttler").expect("scuttler");
    assert_eq!(def.model_path(), "models/characters/scuttler.glb");
    assert_eq!(def.nest_model_path(), "models/props/pest_nest.glb");
    assert!(def.eats().contains(&protocol::economy::GoodKind::Food));
    assert!(!def.damage.is_empty());
    assert!(def.spread.spacing <= def.spread.radius);
}

// ---------------------------------------------------------------------------
// Rooms, research, priorities and what clients see

/// Floors `area` and designates it a room of `kind`.
fn designate(app: &mut App, area: TileRect, kind: &str) -> RoomId {
    app.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message: BuildCommand::PlaceFloor {
            rect: area,
            floor: FloorId(1),
        },
    });
    app.update();
    app.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message: RoomCommand::Designate {
            rect: area,
            kind: kind.into(),
            name: None,
        },
    });
    app.update();
    app.world()
        .resource::<RoomMap>()
        .at(TilePos::new(area.min_x, area.min_z, area.level))
        .expect("designated")
}

#[test]
fn nests_prefer_rooms_that_hold_food() {
    let mut app = app();
    // Two walled corners, alike in every way but one: the second is the
    // back corner of a diner.
    let open_corner = TilePos::new(10, 10, 0);
    let diner_corner = TilePos::new(30, 10, 0);
    {
        use protocol::build::WallId;
        let mut grid = app.world_mut().resource_mut::<Grid>();
        for corner in [open_corner, diner_corner] {
            grid.set_wall(corner.north_edge(), WallId(1));
            grid.set_wall(corner.west_edge(), WallId(1));
        }
    }
    let diner = designate(&mut app, rect(30, 10, 35, 15), "diner");
    mess(&mut app, rect(8, 8, 14, 14), 140, 1);
    mess(&mut app, rect(28, 8, 34, 14), 140, 1);
    let rooms = app.world().resource::<Rooms>();
    assert!(
        rooms
            .get(diner)
            .is_some_and(|room| room.serves(RoomNeed::Hunger))
    );

    // Food: the same mess is richer in the diner.
    let a = spawn_nest(&mut app, TilePos::new(11, 11, 0), 3.0);
    let b = spawn_nest(&mut app, TilePos::new(31, 11, 0), 3.0);
    ticks(&mut app, tuning::UPDATE_TICKS);
    let food = |app: &App, e: Entity| app.world().get::<Colony>(e).unwrap().food;
    let (outside, inside) = (food(&app, a), food(&app, b));
    eprintln!("food outside {outside:.1}, in the diner {inside:.1}");
    assert!(inside > outside * 1.2, "{inside} vs {outside}");

    // Placement: the diner's corner scores higher shelter than the open one.
    app.world_mut().despawn(a);
    app.world_mut().despawn(b);
    let world = app.world();
    let mut larder = Larder::default();
    larder.food_rooms.insert(diner);
    let ctx = SiteContext {
        grid: world.resource::<Grid>(),
        site: world.resource::<Site>(),
        index: world.resource::<ObjectIndex>(),
        data: world.resource::<GameData>(),
        food: larder.food(Some(world.resource::<RoomMap>())),
    };
    let in_diner = shelter(&ctx, diner_corner).unwrap();
    let in_open = shelter(&ctx, open_corner).unwrap();
    assert_eq!(in_diner, in_open + tuning::FOOD_ROOM_SHELTER);
    // Open floor in the diner is still no place for a nest.
    assert_eq!(shelter(&ctx, TilePos::new(33, 13, 0)), None);
    let fields = world.resource::<Fields>();
    let both = rect(5, 5, 35, 15);
    assert_eq!(
        best_site(&ctx, fields, both, TilePos::new(10, 10, 0), &[], 3),
        Some(diner_corner),
        "the diner wins even from further away"
    );
}

#[test]
fn research_slows_pest_growth_and_arrival() {
    let grow = |factor: Option<f32>| {
        let mut app = app();
        if let Some(by) = factor {
            let mut modifiers = Modifiers::default();
            modifiers.apply(&Effect::Factor(Factor::PestGrowth, by));
            app.insert_resource(modifiers);
        }
        let nest = spawn_nest(&mut app, TilePos::new(30, 30, 0), 3.0);
        mess(&mut app, rect(26, 26, 34, 34), 120, 0);
        hours(&mut app, 24);
        app.world().get::<Colony>(nest).unwrap().population
    };
    let normal = grow(None);
    let slow = grow(Some(0.5));
    eprintln!("a day of growth: {normal:.1} normally, {slow:.1} with research");
    let def: PestDef = ron::from_str(PEST).unwrap();
    let expected = rules::grow(3.0, 65.0, &def.growth, 0.5, 1.0);
    assert!(slow < normal * 0.8, "{slow} vs {normal}");
    assert!((slow - expected).abs() < 1.5, "{slow} vs {expected}");

    // A factor of zero means no new nests at all, however sure they were.
    let mut app = app();
    sure_things(&mut app);
    let mut modifiers = Modifiers::default();
    modifiers.apply(&Effect::Factor(Factor::PestGrowth, 0.0));
    app.insert_resource(modifiers);
    mess(&mut app, rect(60, 60, 68, 68), 200, 1);
    place(&mut app, "crate", 66, 66, 0);
    hours(&mut app, 24);
    assert!(nests(&mut app).is_empty());
}

#[test]
fn a_clearing_job_is_raised_as_the_nest_grows() {
    let mut app = app();
    let tile = TilePos::new(30, 30, 0);
    // Big enough to be noticed.
    let nest = spawn_nest(&mut app, tile, 30.0);
    ticks(&mut app, tuning::UPDATE_TICKS);
    let id = app.world().get::<Colony>(nest).unwrap().job.unwrap();
    let first = app
        .world()
        .resource::<JobBoard>()
        .job(id)
        .unwrap()
        .spec
        .priority;
    let shown = app.world().get::<Nest>(nest).unwrap().population;
    assert_eq!(first, rules::clear_priority(shown));
    assert!(first < tuning::CLEAR_PRIORITY_MAX);
    app.world_mut().get_mut::<Colony>(nest).unwrap().population = 100.0;
    mess(&mut app, rect(20, 20, 40, 40), 255, 5);
    ticks(&mut app, tuning::UPDATE_TICKS);
    let board = app.world().resource::<JobBoard>();
    let job = board.job(id).expect("the same job");
    assert_eq!(job.spec.priority, tuning::CLEAR_PRIORITY_MAX);
    assert_eq!(app.world().get::<Colony>(nest).unwrap().job, Some(id));
}

#[test]
fn undiscovered_nests_are_hidden_from_clients_until_seen() {
    let mut app = app();
    let nest = spawn_nest(&mut app, TilePos::new(10, 10, 0), 3.0);
    app.world_mut().flush();
    assert!(app.world().get::<Undiscovered>(nest).is_some());
    let seen = app
        .world_mut()
        .spawn((
            Nest {
                pest: "nibbler".into(),
                tile: TilePos::new(40, 40, 0),
                population: 3,
                discovered: true,
            },
            Colony::default(),
            Replicated,
        ))
        .id();
    app.world_mut().flush();
    assert!(app.world().get::<Undiscovered>(seen).is_none());
    // Someone walks past the first.
    app.world_mut().spawn(PeonMotion {
        pos: Vec3::new(10.5, 0.0, 11.5),
        ..default()
    });
    ticks(&mut app, tuning::UPDATE_TICKS);
    assert!(app.world().get::<Nest>(nest).unwrap().discovered);
    assert!(app.world().get::<Undiscovered>(nest).is_none());
}

#[test]
fn food_rooms_are_diners_snack_bars_and_stocked_shops() {
    use bevy::ecs::system::RunSystemOnce;
    let mut app = app();
    let diner = designate(&mut app, rect(10, 10, 15, 15), "diner");
    let snacks = designate(&mut app, rect(20, 10, 23, 12), "snack_bar");
    let stocked = designate(&mut app, rect(30, 10, 34, 14), "shop");
    let bare = designate(&mut app, rect(40, 10, 44, 14), "shop");
    let lounge = designate(&mut app, rect(50, 10, 54, 14), "lounge");
    cabinet(&mut app, 31, 11, 5);
    let empty = cabinet(&mut app, 41, 11, 0);
    // A shelf of nothing edible counts in a lounge only if it holds food.
    cabinet(&mut app, 51, 11, 0);
    app.update();
    assert_eq!(
        app.world().resource::<Rooms>().room_of_object(empty),
        Some(bare)
    );
    let food: BTreeSet<RoomId> = app
        .world_mut()
        .run_system_once(
            |world: Surroundings,
             bins: Query<&Bin>,
             stocks: Query<&Stock>,
             wearing: Query<(), With<Condition>>| {
                Larder::gather(
                    &world.index,
                    &world.data,
                    world.rooms.as_deref(),
                    &bins,
                    &stocks,
                    &wearing,
                )
                .food_rooms
            },
        )
        .unwrap();
    assert!(food.contains(&diner) && food.contains(&snacks));
    assert!(food.contains(&stocked), "a shop with stock");
    assert!(!food.contains(&bare), "an empty shop has nothing");
    assert!(!food.contains(&lounge));
}
