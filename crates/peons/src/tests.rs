use super::*;
use protocol::build::{BuildCommand, WallId};
use protocol::coords::{Rotation, Vertex, WallRun};
use protocol::economy::{Ledger, Money};

/// Crew events seen by the test.
#[derive(Resource, Default)]
struct Boarded(Vec<(Entity, Entity)>);

fn test_app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        content::ContentPlugin::default(),
        net::NetPlugin::default(),
        clock::ClockPlugin,
        grid::GridPlugin::default(),
        build::BuildPlugin,
        rooms::RoomsPlugin,
        nav::NavPlugin,
        jobs::JobsPlugin,
        economy::EconomyPlugin,
        PeonsPlugin,
    ));
    app.init_resource::<Boarded>().add_observer(
        |boarded: On<CrewBoarded>, mut seen: ResMut<Boarded>| {
            seen.0.push((boarded.ship, boarded.peon))
        },
    );
    app.finish();
    app.cleanup();
    app.update();
    app
}

fn send(app: &mut App, message: BuildCommand) {
    app.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message,
    });
    app.update();
}

fn place(app: &mut App, def: &str, x: i32, z: i32, turns: u8) {
    send(
        app,
        BuildCommand::PlaceObject {
            def: def.into(),
            origin: TilePos::new(x, z, 0),
            rotation: Rotation::quarter_turns(turns),
        },
    );
}

fn wall(app: &mut App, a: (i32, i32), b: (i32, i32)) {
    send(
        app,
        BuildCommand::PlaceWalls {
            run: WallRun::between(Vertex::new(a.0, a.1, 0), Vertex::new(b.0, b.1, 0)),
            wall: WallId(1),
        },
    );
}

/// Fills every shelf and stops automatic orders, so tests control stock.
fn stock_everything(app: &mut App, units: Option<u32>) {
    let mut stocks = app.world_mut().query::<&mut Stock>();
    for mut stock in stocks.iter_mut(app.world_mut()) {
        for slot in &mut stock.slots {
            slot.units = units.unwrap_or(slot.capacity);
            slot.auto_restock = false;
        }
    }
}

fn set_prices(app: &mut App, price: Money) {
    let mut stocks = app.world_mut().query::<&mut Stock>();
    for mut stock in stocks.iter_mut(app.world_mut()) {
        for slot in &mut stock.slots {
            slot.price = price;
        }
    }
}

const RAMP: Vec3 = Vec3::new(5.5, 0.0, 5.5);

/// A pretend ship and one crew member with the given needs.
fn crew(app: &mut App, thirst: u8, hunger: u8) -> (Entity, Entity) {
    let ship = app.world_mut().spawn_empty().id();
    app.world_mut().trigger(SpawnCrew {
        ship,
        ramp: Pose::new(RAMP, 0.0),
    });
    app.world_mut().flush();
    let mut peons = app
        .world_mut()
        .query::<(Entity, &Peon, &mut PeonStatus, &mut Brain)>();
    let mut found = None;
    for (entity, peon, mut status, mut brain) in peons.iter_mut(app.world_mut()) {
        if crew_of(peon) == Some(ship) {
            status.needs = Needs {
                thirst,
                hunger,
                ..default()
            };
            status.thought = strongest_need(&status.needs).and_then(needs::need_thought);
            // No needs growing mid-test unless a test asks.
            brain.growth = [0.0; Need::COUNT];
            brain.tolerance = 1.2;
            // No benches or strolls unless a test asks.
            brain.had_leisure = true;
            found = Some(entity);
        }
    }
    (ship, found.expect("crew spawned"))
}

fn tick(app: &mut App) {
    app.world_mut().run_schedule(FixedUpdate);
}

fn run_until(app: &mut App, limit: u64, what: &str, mut done: impl FnMut(&mut App) -> bool) {
    for _ in 0..limit {
        tick(app);
        if done(app) {
            return;
        }
    }
    panic!("timed out waiting for {what}");
}

fn boarded(app: &App, peon: Entity) -> bool {
    app.world()
        .resource::<Boarded>()
        .0
        .iter()
        .any(|(_, p)| *p == peon)
}

fn status(app: &App, peon: Entity) -> Option<PeonStatus> {
    app.world().get::<PeonStatus>(peon).copied()
}

fn motion(app: &App, peon: Entity) -> Option<PeonMotion> {
    app.world().get::<PeonMotion>(peon).copied()
}

fn task(app: &App, peon: Entity) -> Option<Task> {
    app.world().get::<Brain>(peon).map(|brain| brain.task)
}

/// Runs until `peon` boards, collecting every thought it had.
fn thoughts_until_boarded(app: &mut App, peon: Entity, limit: u64) -> Vec<Thought> {
    let mut thoughts = Vec::new();
    run_until(app, limit, "boarding", |app| {
        if let Some(thought) = status(app, peon).and_then(|s| s.thought)
            && thoughts.last() != Some(&thought)
        {
            thoughts.push(thought);
        }
        boarded(app, peon)
    });
    thoughts
}

fn sold(app: &App) -> u32 {
    app.world().resource::<Ledger>().all_time.units_sold()
}

#[test]
fn crew_spawn_with_species_names_and_needs() {
    let mut app = test_app();
    let ship = app.world_mut().spawn_empty().id();
    for _ in 0..12 {
        app.world_mut().trigger(SpawnCrew {
            ship,
            ramp: Pose::new(RAMP, 1.0),
        });
    }
    app.world_mut().flush();
    let data = app.world().resource::<GameData>().clone();
    let mut peons = app.world_mut().query::<(&Peon, &PeonMotion, &PeonStatus)>();
    let mut species = std::collections::HashSet::new();
    for (peon, motion, status) in peons.iter(app.world()) {
        let def = data.species(&peon.species).expect("a real species");
        species.insert(peon.species.clone());
        assert!(!peon.name.is_empty());
        assert_eq!(peon.role, PeonRole::Crew { ship });
        assert_eq!(
            (motion.pos, motion.heading, motion.moving),
            (RAMP, 1.0, false)
        );
        assert_eq!(motion.speed, def.walk_speed);
        assert!(status.needs.thirst <= 100 && status.needs.hunger <= 100);
    }
    assert!(species.len() > 2, "a mix of species");
    // Each species grows its needs at its own rates.
    let rates: std::collections::HashSet<String> = data
        .species
        .iter()
        .map(|s| format!("{:?}", s.growth))
        .collect();
    assert_eq!(rates.len(), data.species.len(), "species-dependent growth");
}

#[test]
fn a_thirsty_crew_member_buys_a_drink_and_boards() {
    let mut app = test_app();
    // Facing -Z, so its `use` socket is at about (12.5, 9.2).
    place(&mut app, "drink_cabinet", 12, 10, 2);
    stock_everything(&mut app, None);
    let (ship, peon) = crew(&mut app, 90, 0);
    let start = motion(&app, peon).unwrap().pos;
    let mut walked = false;
    let mut bought = false;
    run_until(&mut app, 600, "boarding", |app| {
        if let Some(m) = motion(app, peon) {
            walked |= m.moving && m.pos != start;
        }
        bought |= status(app, peon).is_some_and(|s| s.activity == Activity::Buying);
        boarded(app, peon)
    });
    assert!(walked && bought);
    assert_eq!(sold(&app), 1);
    let ledger = app.world().resource::<Ledger>();
    assert!(ledger.all_time.revenue() > Money::ZERO);
    assert_eq!(app.world().resource::<Boarded>().0, [(ship, peon)]);
    assert!(
        app.world().get_entity(peon).is_err(),
        "despawned once aboard"
    );
}

#[test]
fn walking_reaches_the_use_socket_and_faces_the_object() {
    let mut app = test_app();
    place(&mut app, "drink_cabinet", 12, 10, 2);
    stock_everything(&mut app, None);
    let (_, peon) = crew(&mut app, 90, 0);
    run_until(&mut app, 400, "buying", |app| {
        status(app, peon).is_some_and(|s| s.activity == Activity::Buying)
    });
    let at = motion(&app, peon).unwrap();
    let object = app
        .world()
        .resource::<ObjectIndex>()
        .iter()
        .next()
        .map(|(_, o)| o.clone())
        .unwrap();
    let metas = app.world().resource::<ModelMetas>();
    let socket = metas.object_socket(&object, "use").unwrap();
    assert!(at.pos.distance(Vec3::new(socket.pos.x, 0.0, socket.pos.z)) < 1e-3);
    assert!(content::wrap_angle(at.heading - socket.yaw).abs() < 1e-4);
    assert!(!at.moving);
}

#[test]
fn hungry_and_thirsty_crew_go_for_both() {
    let mut app = test_app();
    place(&mut app, "drink_cabinet", 12, 10, 2);
    place(&mut app, "food_cabinet", 8, 12, 2);
    stock_everything(&mut app, None);
    let (_, peon) = crew(&mut app, 70, 90);
    let thoughts = thoughts_until_boarded(&mut app, peon, 1500);
    assert_eq!(sold(&app), 2, "{thoughts:?}");
    let ledger = app.world().resource::<Ledger>();
    let kinds: Vec<&str> = ledger
        .all_time
        .goods
        .iter()
        .map(|g| g.good.as_str())
        .collect();
    assert_eq!(kinds.len(), 2);
    // Hunger was stronger, so food came first.
    assert_eq!(thoughts.first(), Some(&Thought::Hungry));
}

#[test]
fn sold_out_and_too_expensive_end_well() {
    // Nothing on the shelf.
    let mut app = test_app();
    place(&mut app, "drink_cabinet", 12, 10, 2);
    stock_everything(&mut app, Some(0));
    let (_, peon) = crew(&mut app, 90, 0);
    let thoughts = thoughts_until_boarded(&mut app, peon, 600);
    assert!(thoughts.contains(&Thought::OutOfStock), "{thoughts:?}");
    assert_eq!(sold(&app), 0);

    // On the shelf, but at ten times the fair price.
    let mut app = test_app();
    place(&mut app, "drink_cabinet", 12, 10, 2);
    stock_everything(&mut app, None);
    set_prices(&mut app, Money::credits(30));
    let (_, peon) = crew(&mut app, 90, 0);
    let thoughts = thoughts_until_boarded(&mut app, peon, 600);
    assert!(thoughts.contains(&Thought::TooExpensive), "{thoughts:?}");
    assert_eq!(sold(&app), 0);
    let refused: u32 = app
        .world()
        .resource::<Ledger>()
        .all_time
        .goods
        .iter()
        .map(|g| g.refused)
        .sum();
    assert_eq!(refused, 1);
}

#[test]
fn nothing_reachable_ends_well() {
    let mut app = test_app();
    place(&mut app, "drink_cabinet", 12, 10, 2);
    stock_everything(&mut app, None);
    // Box the cabinet in: walls round tiles (11..=13, 8..=11).
    wall(&mut app, (11, 8), (14, 8));
    wall(&mut app, (11, 12), (14, 12));
    wall(&mut app, (11, 8), (11, 12));
    wall(&mut app, (14, 8), (14, 12));
    let (_, peon) = crew(&mut app, 90, 0);
    let thoughts = thoughts_until_boarded(&mut app, peon, 300);
    assert!(thoughts.contains(&Thought::CannotReach), "{thoughts:?}");
    assert_eq!(sold(&app), 0);
}

#[test]
fn a_cabinet_bulldozed_mid_walk_ends_well() {
    let mut app = test_app();
    place(&mut app, "drink_cabinet", 20, 20, 2);
    stock_everything(&mut app, None);
    let (_, peon) = crew(&mut app, 90, 0);
    run_until(&mut app, 100, "setting off", |app| {
        matches!(task(app, peon), Some(Task::GoShop { .. }))
            && motion(app, peon).is_some_and(|m| m.moving)
    });
    send(
        &mut app,
        BuildCommand::RemoveObject {
            tile: TilePos::new(20, 20, 0),
        },
    );
    thoughts_until_boarded(&mut app, peon, 600);
    assert_eq!(sold(&app), 0);
}

#[test]
fn walls_built_mid_walk_trigger_a_new_route() {
    let mut app = test_app();
    place(&mut app, "drink_cabinet", 20, 5, 3);
    stock_everything(&mut app, None);
    let (_, peon) = crew(&mut app, 90, 0);
    run_until(&mut app, 100, "setting off", |app| {
        motion(app, peon).is_some_and(|m| m.moving)
    });
    // A wall straight across the way, with a gap at the north end.
    wall(&mut app, (10, 2), (10, 12));
    let revision = app.world().resource::<NavGrid>().revision();
    tick(&mut app);
    assert_eq!(
        app.world().get::<Walker>(peon).map(|w| w.revision),
        Some(revision),
        "replanned on the new map"
    );
    thoughts_until_boarded(&mut app, peon, 1200);
    assert_eq!(sold(&app), 1);
}

#[test]
fn customers_queue_for_a_busy_cabinet() {
    let mut app = test_app();
    place(&mut app, "drink_cabinet", 12, 10, 2);
    stock_everything(&mut app, None);
    let (_, first) = crew(&mut app, 90, 0);
    let (_, second) = crew(&mut app, 90, 0);
    let mut queued = false;
    run_until(&mut app, 1200, "both aboard", |app| {
        let activities = [first, second].map(|p| status(app, p).map(|s| s.activity));
        if activities.contains(&Some(Activity::Queuing)) {
            queued = true;
        }
        assert!(
            !(activities[0] == Some(Activity::Buying) && activities[1] == Some(Activity::Buying)),
            "one at a time"
        );
        boarded(app, first) && boarded(app, second)
    });
    assert!(queued);
    assert_eq!(sold(&app), 2);
}

#[test]
fn recalled_crew_drop_everything_and_board() {
    let mut app = test_app();
    place(&mut app, "drink_cabinet", 30, 30, 2);
    stock_everything(&mut app, None);
    let (ship, peon) = crew(&mut app, 90, 0);
    run_until(&mut app, 300, "getting some way off", |app| {
        matches!(task(app, peon), Some(Task::GoShop { .. }))
            && motion(app, peon).is_some_and(|m| m.pos.distance(RAMP) > 4.0)
    });
    app.world_mut().trigger(RecallCrew { ship });
    tick(&mut app);
    assert!(
        matches!(task(&app, peon), Some(Task::GoHome)),
        "{:?}",
        task(&app, peon)
    );
    let hurried = motion(&app, peon).unwrap().speed;
    let normal = app.world().get::<Brain>(peon).unwrap().speed;
    assert!(
        (hurried - normal * tuning::HURRY_FACTOR).abs() < 1e-4,
        "recalled crew hurry"
    );
    run_until(&mut app, 300, "boarding", |app| boarded(app, peon));
    assert_eq!(sold(&app), 0);
}

#[test]
fn crew_with_time_to_spare_rest_on_a_bench() {
    let mut app = test_app();
    place(&mut app, "bench", 9, 9, 0);
    let (_, peon) = crew(&mut app, 0, 0);
    app.world_mut().get_mut::<Brain>(peon).unwrap().had_leisure = false;
    // A seed whose first draw chooses leisure.
    let seed = (0..)
        .find(|&seed| fastrand::Rng::with_seed(seed).f64() < tuning::LEISURE_CHANCE)
        .unwrap();
    app.insert_resource(PeonRng(fastrand::Rng::with_seed(seed)));
    run_until(&mut app, 300, "a rest", |app| {
        matches!(task(app, peon), Some(Task::Rest { .. }))
    });
    let seated = motion(&app, peon).unwrap();
    assert_eq!(status(&app, peon).unwrap().activity, Activity::Resting);
    let bench = app
        .world()
        .resource::<ObjectIndex>()
        .iter()
        .next()
        .map(|(_, o)| o.clone())
        .unwrap();
    let seats = app
        .world()
        .resource::<ModelMetas>()
        .object_sockets(&bench, "seat");
    assert!(
        seats
            .iter()
            .any(|(_, pose)| pose.pos.distance(seated.pos) < 1e-3),
        "sitting on a seat socket"
    );
    let claims = app.world().resource::<Claims>();
    assert_eq!(claims.seats.len(), 1);
    thoughts_until_boarded(&mut app, peon, 400);
    assert!(app.world().resource::<Claims>().seats.is_empty());
}

#[test]
fn a_ship_leaving_takes_its_crew_off_the_map() {
    let mut app = test_app();
    let (ship, peon) = crew(&mut app, 90, 0);
    let (_, other) = crew(&mut app, 90, 0);
    app.world_mut().trigger(ShipLeaving { ship });
    app.world_mut().flush();
    assert!(app.world().get_entity(peon).is_err());
    assert!(
        app.world().get_entity(other).is_ok(),
        "other ships' crew stay"
    );
    // Crew whose ship has vanished are tidied away too.
    let PeonRole::Crew { ship: other_ship } = app.world().get::<Peon>(other).unwrap().role else {
        panic!("crew");
    };
    app.world_mut().despawn(other_ship);
    tick(&mut app);
    app.world_mut().flush();
    assert!(app.world().get_entity(other).is_err());
}

#[test]
fn crew_walled_off_from_home_still_get_back() {
    let mut app = test_app();
    let (_, peon) = crew(&mut app, 0, 0);
    // Wall the ramp tile in after they have stepped off it.
    app.world_mut().get_mut::<PeonMotion>(peon).unwrap().pos = Vec3::new(9.5, 0.0, 9.5);
    wall(&mut app, (5, 5), (6, 5));
    wall(&mut app, (5, 6), (6, 6));
    wall(&mut app, (5, 5), (5, 6));
    wall(&mut app, (6, 5), (6, 6));
    thoughts_until_boarded(&mut app, peon, 300);
}

#[test]
fn walking_speed_does_not_depend_on_frames() {
    // Ticks are the only clock: the same number of ticks covers the same
    // ground however many frames they are spread over.
    let walk_for = |ticks: u64| {
        let mut app = test_app();
        place(&mut app, "drink_cabinet", 30, 5, 3);
        stock_everything(&mut app, None);
        let (_, peon) = crew(&mut app, 90, 0);
        for _ in 0..ticks {
            tick(&mut app);
        }
        motion(&app, peon).unwrap().pos
    };
    assert_eq!(walk_for(60), walk_for(60));
}

#[test]
fn ground_objects_raise_the_walking_surface() {
    let mut app = test_app();
    place(&mut app, "landing_pad", 0, 0, 0);
    let world = app.world();
    let broken = HashSet::new();
    let surroundings = Surroundings::new(
        0,
        world.resource::<NavGrid>(),
        world.resource::<ObjectIndex>(),
        world.resource::<ModelMetas>(),
        world.resource::<GameData>(),
        &broken,
    );
    assert!((surroundings.surface_y(TilePos::new(3, 3, 0)) - 0.15).abs() < 1e-4);
    assert_eq!(surroundings.surface_y(TilePos::new(20, 20, 0)), 0.0);
}

// ---------------------------------------------------------------------------
// Queues, routes, broken objects, surroundings, stairs

fn command<M: Message>(app: &mut App, message: M) {
    app.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message,
    });
    app.update();
}

fn cabinet(app: &App) -> Entity {
    app.world()
        .resource::<ObjectIndex>()
        .iter()
        .find(|(_, o)| o.def == "drink_cabinet")
        .map(|(e, _)| e)
        .unwrap()
}

#[test]
fn three_peons_queue_in_a_line_and_move_up() {
    let mut app = test_app();
    // Facing -Z: the use socket is at (12.5, 9.7), facing +Z into it, so the
    // line runs back towards -Z.
    place(&mut app, "drink_cabinet", 12, 10, 2);
    stock_everything(&mut app, None);
    let shop = cabinet(&app);
    let peons: Vec<Entity> = (0..3).map(|_| crew(&mut app, 90, 0).1).collect();
    for &peon in &peons {
        app.world_mut().get_mut::<Brain>(peon).unwrap().speed = 1.2;
    }
    // Hold the first customer at the counter until the others have lined up.
    run_until(&mut app, 300, "a buyer", |app| {
        peons
            .iter()
            .any(|&p| matches!(task(app, p), Some(Task::Buy { .. })))
    });
    let buyer = *peons
        .iter()
        .find(|&&p| matches!(task(&app, p), Some(Task::Buy { .. })))
        .unwrap();
    let hold = |app: &mut App, until: u64| {
        if let Some(mut brain) = app.world_mut().get_mut::<Brain>(buyer)
            && let Task::Buy { until: u, .. } = &mut brain.task
        {
            *u = until;
        }
    };
    hold(&mut app, u64::MAX);
    run_until(&mut app, 300, "two in line, standing", |app| {
        peons.iter().filter(|&&p| p != buyer).all(|&p| {
            status(app, p).is_some_and(|s| s.activity == Activity::Queuing)
                && motion(app, p).is_some_and(|m| !m.moving)
        })
    });
    let line = app.world().resource::<Claims>().queues[&shop].clone();
    assert_eq!(line.len(), 3);
    assert_eq!(line[0], buyer);
    let socket = {
        let world = app.world();
        let object = world.resource::<ObjectIndex>().get(shop).unwrap().clone();
        world
            .resource::<ModelMetas>()
            .object_socket(&object, "use")
            .unwrap()
    };
    let at = |app: &App, p: Entity| motion(app, p).unwrap().pos;
    let (second, third) = (line[1], line[2]);
    let spacing = tuning::QUEUE_SPACING;
    // One behind another, straight back from the socket.
    for (place, peon) in [(1.0, second), (2.0, third)] {
        let pos = at(&app, peon);
        assert!((pos.x - socket.pos.x).abs() < 1e-3, "{pos}");
        assert!(
            (pos.z - (socket.pos.z - spacing * place)).abs() < 1e-3,
            "place {place}: {pos}"
        );
        // Facing the one ahead.
        assert!(content::wrap_angle(motion(&app, peon).unwrap().heading).abs() < 1e-3);
    }
    // The buyer finishes; the line moves up.
    let now = app.world().resource::<GameClock>().tick;
    hold(&mut app, now);
    run_until(&mut app, 200, "the second at the counter", |app| {
        matches!(task(app, second), Some(Task::Buy { .. }))
    });
    run_until(&mut app, 50, "the third moved up", |app| {
        motion(app, third)
            .is_some_and(|m| !m.moving && (m.pos.z - (socket.pos.z - spacing)).abs() < 1e-3)
    });
    for &peon in &peons {
        thoughts_until_boarded(&mut app, peon, 1500);
    }
    assert_eq!(sold(&app), 3);
}

#[test]
fn walkers_replan_only_when_their_route_breaks() {
    let mut app = test_app();
    place(&mut app, "drink_cabinet", 30, 5, 3);
    stock_everything(&mut app, None);
    let walkers: Vec<Entity> = (0..10).map(|_| crew(&mut app, 90, 0).1).collect();
    run_until(&mut app, 100, "all setting off", |app| {
        walkers.iter().all(|&p| {
            matches!(task(app, p), Some(Task::GoShop { .. }))
                && motion(app, p).is_some_and(|m| m.moving)
        })
    });
    let routes = |app: &App| -> Vec<VecDeque<Vec3>> {
        walkers
            .iter()
            .map(|&p| app.world().get::<Walker>(p).unwrap().route.clone())
            .collect()
    };
    // A wall well away from every route: the map changes, nobody replans.
    let before = routes(&app);
    wall(&mut app, (5, 40), (9, 40));
    let revision = app.world().resource::<NavGrid>().revision();
    tick(&mut app);
    for (&peon, old) in walkers.iter().zip(&before) {
        let walker = app.world().get::<Walker>(peon).unwrap();
        assert_eq!(walker.revision, revision, "checked against the new map");
        assert!(!walker.broken);
        assert!(
            walker.route.len() == old.len() || walker.route.len() + 1 == old.len(),
            "same route, maybe one point further along"
        );
        assert_eq!(walker.route.back(), old.back());
    }
    // A wall straight across the way: every route breaks, and the replans
    // are spread over ticks.
    wall(&mut app, (10, 0), (10, 12));
    tick(&mut app);
    let broken = walkers
        .iter()
        .filter(|&&p| app.world().get::<Walker>(p).unwrap().broken)
        .count();
    assert_eq!(broken, walkers.len() - tuning::REPLANS_PER_TICK as usize);
    tick(&mut app);
    assert!(
        walkers
            .iter()
            .all(|&p| !app.world().get::<Walker>(p).unwrap().broken)
    );
    for &peon in &walkers {
        thoughts_until_boarded(&mut app, peon, 3000);
    }
    assert_eq!(sold(&app), 10);
}

#[test]
fn out_of_order_objects_are_skipped() {
    let mut app = test_app();
    place(&mut app, "drink_cabinet", 12, 10, 2);
    stock_everything(&mut app, None);
    let shop = cabinet(&app);
    app.world_mut().entity_mut(shop).insert(OutOfOrder);
    let (_, peon) = crew(&mut app, 90, 0);
    let thoughts = thoughts_until_boarded(&mut app, peon, 600);
    assert!(thoughts.contains(&Thought::Broken), "{thoughts:?}");
    assert_eq!(sold(&app), 0);

    // Breaking down while a customer walks over sends them away too.
    app.world_mut().entity_mut(shop).remove::<OutOfOrder>();
    let (_, peon) = crew(&mut app, 90, 0);
    run_until(&mut app, 100, "setting off", |app| {
        matches!(task(app, peon), Some(Task::GoShop { .. }))
    });
    app.world_mut().entity_mut(shop).insert(OutOfOrder);
    let thoughts = thoughts_until_boarded(&mut app, peon, 600);
    assert!(thoughts.contains(&Thought::Broken), "{thoughts:?}");
    assert_eq!(sold(&app), 0);

    // Repaired, it sells again.
    app.world_mut().entity_mut(shop).remove::<OutOfOrder>();
    let (_, peon) = crew(&mut app, 90, 0);
    thoughts_until_boarded(&mut app, peon, 600);
    assert_eq!(sold(&app), 1);
}

/// Grime and litter for tests, without the fields plugin.
fn grime(app: &mut App, x0: i32, z0: i32, x1: i32, z1: i32, grime: u8) {
    if !app.world().contains_resource::<Fields>() {
        app.insert_resource(Fields::default());
    }
    let mut fields = app.world_mut().resource_mut::<Fields>();
    for z in z0..=z1 {
        for x in x0..=x1 {
            fields.set(
                protocol::fields::FieldKind::Grime,
                TilePos::new(x, z, 0),
                grime,
            );
        }
    }
}

#[test]
fn disgust_lowers_what_customers_pay() {
    // Priced a little under what they will pay when happy.
    let run = |filthy: bool| {
        let mut app = test_app();
        place(&mut app, "drink_cabinet", 12, 10, 2);
        stock_everything(&mut app, None);
        let data = app.world().resource::<GameData>().clone();
        let mut stocks = app.world_mut().query::<&mut Stock>();
        for mut stock in stocks.iter_mut(app.world_mut()) {
            for slot in &mut stock.slots {
                slot.price = data.good(&slot.good).unwrap().fair_price.scaled(1.15);
            }
        }
        if filthy {
            grime(&mut app, 4, 4, 14, 9, 140);
        }
        let (_, peon) = crew(&mut app, 90, 0);
        let thoughts = thoughts_until_boarded(&mut app, peon, 600);
        (sold(&app), thoughts)
    };
    let (clean_sales, clean) = run(false);
    assert_eq!(clean_sales, 1, "{clean:?}");
    assert!(!clean.contains(&Thought::Disgusted));
    let (filthy_sales, filthy) = run(true);
    assert!(filthy.contains(&Thought::Disgusted), "{filthy:?}");
    assert!(filthy.contains(&Thought::TooExpensive), "{filthy:?}");
    assert_eq!(filthy_sales, 0);
    // Once disgusted, 1.15 x fair is past what they will pay.
    assert!(senses::disgusted_tolerance(1.2, 1) < 1.15);
    assert_eq!(senses::disgusted_tolerance(1.2, 0), 1.2);
}

#[test]
fn nests_disgust_and_filth_trips_people_up() {
    let mut app = test_app();
    place(&mut app, "drink_cabinet", 12, 10, 2);
    stock_everything(&mut app, None);
    app.world_mut().spawn(Nest {
        pest: "roach".into(),
        tile: TilePos::new(8, 7, 0),
        population: 12,
        discovered: true,
    });
    let (_, peon) = crew(&mut app, 90, 0);
    let mut disgust = 0;
    run_until(&mut app, 100, "walking past the nest", |app| {
        disgust = app.world().get::<Brain>(peon).map_or(0, |b| b.disgust);
        disgust > 0
    });
    assert_eq!(
        status(&app, peon).unwrap().thought,
        Some(Thought::Disgusted)
    );
    thoughts_until_boarded(&mut app, peon, 600);

    // Filthy floor everywhere: somebody slips, stops, and carries on.
    let mut app = test_app();
    place(&mut app, "drink_cabinet", 30, 30, 2);
    stock_everything(&mut app, None);
    grime(&mut app, 0, 0, 40, 40, 220);
    let peons: Vec<Entity> = (0..6).map(|_| crew(&mut app, 90, 0).1).collect();
    let mut stumbled = false;
    run_until(&mut app, 3000, "everyone aboard", |app| {
        for &p in &peons {
            if let Some(s) = status(app, p)
                && s.activity == Activity::Stumbling
            {
                stumbled = true;
                assert_eq!(s.thought, Some(Thought::Slipped));
                assert!(!motion(app, p).unwrap().moving);
            }
        }
        peons.iter().all(|&p| boarded(app, p))
    });
    assert!(stumbled);
}

#[test]
fn a_peon_climbs_stairs_at_the_right_heights() {
    let mut app = test_app();
    // Floor on both levels where the stairs land, then stairs facing +Z at
    // (20, 20..=23): the entry is (20, 24) on the ground, the landing
    // (20, 19) upstairs.
    for level in [0, 1] {
        command(
            &mut app,
            BuildCommand::PlaceFloor {
                rect: protocol::coords::TileRect::from_corners(
                    TilePos::new(15, 10, level),
                    TilePos::new(25, 19, level),
                ),
                floor: protocol::build::FloorId(1),
            },
        );
    }
    place(&mut app, "stairs", 20, 20, 0);
    let nav = app.world().resource::<NavGrid>();
    let step = nav
        .links()
        .next()
        .expect("the stairs make a link between the levels");
    let (entry, landing) = (step.from, step.to);
    assert_eq!(entry.level, 0);
    assert_eq!(landing.level, 1);
    // A crew member at the foot of the stairs heads upstairs.
    let (_, peon) = crew(&mut app, 0, 0);
    {
        let mut motion = app.world_mut().get_mut::<PeonMotion>(peon).unwrap();
        motion.pos = entry.center() + Vec3::new(0.0, 0.0, 2.0);
    }
    let target = landing.offset(0, -3);
    let ok = {
        let world = app.world();
        let broken = HashSet::new();
        let surroundings = Surroundings::new(
            0,
            world.resource::<NavGrid>(),
            world.resource::<ObjectIndex>(),
            world.resource::<ModelMetas>(),
            world.resource::<GameData>(),
            &broken,
        );
        let mut walker = Walker::default();
        let at = world.get::<PeonMotion>(peon).unwrap().pos;
        let ok = start_walk(
            &mut walker,
            at,
            Pose::new(target.center(), 0.0),
            false,
            &surroundings,
        );
        (ok, walker)
    };
    assert!(ok.0, "a route upstairs");
    app.world_mut().entity_mut(peon).insert(ok.1);
    app.world_mut().get_mut::<Brain>(peon).unwrap().task = Task::Wander;
    let start = step.start;
    let length = Vec2::new(step.end.x - start.x, step.end.z - start.z).length();
    let mut samples = Vec::new();
    run_until(&mut app, 400, "upstairs", |app| {
        let m = motion(app, peon).unwrap();
        samples.push(m.pos);
        !matches!(task(app, peon), Some(Task::Wander))
    });
    let mut on_stairs = 0;
    for pos in &samples {
        let along = Vec2::new(pos.x - start.x, pos.z - start.z);
        let across = (pos.x - start.x).abs();
        if across > 1e-3 {
            continue;
        }
        // Between the entry and the landing, by horizontal distance.
        let d = along.length();
        let moving_up = (pos.z - start.z).signum() == (step.end.z - start.z).signum();
        if !moving_up || d > length {
            continue;
        }
        on_stairs += 1;
        let expected = if d <= 0.5 {
            0.0
        } else if d >= length - 0.5 {
            protocol::coords::LEVEL_HEIGHT
        } else {
            protocol::coords::LEVEL_HEIGHT * (d - 0.5) / (length - 1.0)
        };
        assert!(
            (pos.y - expected).abs() < 1e-3,
            "at {d:.2} m along: height {} vs {expected}",
            pos.y
        );
    }
    assert!(on_stairs > 10, "walked the stairs: {on_stairs} samples");
    let end = motion(&app, peon).unwrap();
    assert!((end.pos.y - protocol::coords::LEVEL_HEIGHT).abs() < 1e-3);
    assert_eq!(TilePos::from_world(end.pos, 1), target);
    assert!((stair_height(start, step.end, start) - 0.0).abs() < 1e-6);
}

// ---------------------------------------------------------------------------
// Staff

use jobs::JobBoard;
use protocol::economy::Wallet;
use protocol::jobs::{JobFinished, JobKind, JobSpec, JobState, StaffRole};
use protocol::peons::{StaffCommand, StaffMember, StaffRoster, StaffState};

fn hire(app: &mut App, role: StaffRole) -> Option<Entity> {
    let before = staff::roster_of(app.world_mut()).len();
    command(app, StaffCommand::Hire { role });
    app.world_mut().flush();
    let roster = staff::roster_of(app.world_mut());
    (roster.len() > before).then(|| roster.last().unwrap().0)
}

fn member(app: &App, entity: Entity) -> Option<StaffMember> {
    app.world().get::<StaffMember>(entity).cloned()
}

fn staff_of(app: &App, entity: Entity) -> Option<Staff> {
    app.world().get::<Staff>(entity).cloned()
}

fn post_job(app: &mut App, kind: JobKind, x: i32, z: i32, work: u32) -> JobId {
    app.world_mut().resource_mut::<JobBoard>().post(JobSpec {
        kind,
        tile: TilePos::new(x, z, 0),
        object: None,
        work,
        priority: 1,
    })
}

fn job_state(app: &App, id: JobId) -> Option<JobState> {
    app.world().resource::<JobBoard>().state(id)
}

fn drain_finished(app: &mut App) -> Vec<JobFinished> {
    app.world_mut()
        .resource_mut::<bevy::ecs::message::Messages<JobFinished>>()
        .drain()
        .collect()
}

fn balance(app: &App) -> Money {
    app.world().resource::<Wallet>().balance
}

fn set_tick(app: &mut App, tick: u64) {
    app.world_mut().resource_mut::<GameClock>().tick = tick;
}

#[test]
fn hiring_charges_the_fee_and_firing_sends_them_off() {
    let mut app = test_app();
    let data = app.world().resource::<GameData>().clone();
    let fee = data.staff(StaffRole::Janitor).unwrap().hire_fee;
    let wage = data.staff(StaffRole::Janitor).unwrap().wage;
    let before = balance(&app);
    let janitor = hire(&mut app, StaffRole::Janitor).expect("hired");
    assert_eq!(balance(&app), before - fee);
    let ledger = app.world().resource::<Ledger>().clone();
    assert_eq!(ledger.today.hiring, fee);
    assert_eq!(ledger.all_time.spending(), fee);
    let peon = app.world().get::<Peon>(janitor).unwrap().clone();
    assert_eq!(
        peon.role,
        PeonRole::Staff {
            role: StaffRole::Janitor
        }
    );
    assert!(data.species(&peon.species).is_some());
    assert!(!peon.name.is_empty());
    let shown = member(&app, janitor).unwrap();
    assert_eq!((shown.role, shown.wage), (StaffRole::Janitor, wage));
    tick(&mut app);
    let roster = app.world().resource::<StaffRoster>().clone();
    assert_eq!(roster.staff.len(), 1);
    assert_eq!(roster.staff[0].name, peon.name);
    assert_eq!(roster.wages_due, wage);
    assert!(!roster.unpaid);

    // Fired: they walk off the site and are gone.
    let id = shown.id;
    command(&mut app, StaffCommand::Fire { staff: id });
    tick(&mut app);
    assert_eq!(member(&app, janitor).unwrap().state, StaffState::Leaving);
    run_until(&mut app, 600, "gone", |app| {
        app.world().get_entity(janitor).is_err()
    });
    tick(&mut app);
    assert!(app.world().resource::<StaffRoster>().staff.is_empty());
    // Firing someone who is not there is refused.
    app.world_mut()
        .resource_mut::<Messages<protocol::feedback::CommandRejected>>()
        .clear();
    command(&mut app, StaffCommand::Fire { staff: id });
    let rejected = app
        .world_mut()
        .resource_mut::<Messages<protocol::feedback::CommandRejected>>()
        .drain()
        .count();
    assert_eq!(rejected, 1);

    // No money, no hire.
    app.world_mut().resource_mut::<Wallet>().balance = fee - Money::credits(1);
    assert_eq!(hire(&mut app, StaffRole::Janitor), None);
    assert_eq!(balance(&app), fee - Money::credits(1));
}

#[test]
fn wages_are_paid_at_the_rollover_and_booked_on_the_day_worked() {
    let mut app = test_app();
    let wage = app
        .world()
        .resource::<GameData>()
        .staff(StaffRole::Technician)
        .unwrap()
        .wage;
    tick(&mut app);
    let hired_at = app.world().resource::<GameClock>().tick;
    let tech = hire(&mut app, StaffRole::Technician).unwrap();
    let before = balance(&app);
    // Midnight of day 1 is 18 game hours after the 6:00 start.
    let midnight = protocol::clock::TICKS_PER_DAY * 3 / 4;
    set_tick(&mut app, midnight - 3);
    for _ in 0..5 {
        tick(&mut app);
    }
    let earned =
        Money(wage.0 * (midnight - hired_at) as i64 / protocol::clock::TICKS_PER_DAY as i64);
    assert!(earned > Money::ZERO && earned < wage);
    let ledger = app.world().resource::<Ledger>().clone();
    assert_eq!(ledger.day, 2);
    assert_eq!(ledger.yesterday.wages, earned, "booked on day 1");
    assert_eq!(ledger.today.wages, Money::ZERO);
    assert_eq!(ledger.all_time.wages, earned);
    assert_eq!(balance(&app), before - earned);
    assert!(!staff_of(&app, tech).unwrap().is_unpaid());
    // A whole day later, a whole day's wage.
    set_tick(&mut app, midnight + protocol::clock::TICKS_PER_DAY - 2);
    for _ in 0..4 {
        tick(&mut app);
    }
    let ledger = app.world().resource::<Ledger>().clone();
    assert_eq!(ledger.yesterday.wages, wage);
    assert_eq!(ledger.all_time.wages, earned + wage);
    // The books still balance.
    assert_eq!(
        balance(&app),
        economy::tuning::STARTING_BALANCE + ledger.all_time.net_cash()
    );
}

#[test]
fn unpaid_staff_stop_working_until_paid() {
    let mut app = test_app();
    let janitor = hire(&mut app, StaffRole::Janitor).unwrap();
    let job = post_job(&mut app, JobKind::CleanTile, 30, 30, 5000);
    run_until(&mut app, 1500, "working", |app| {
        member(app, janitor).is_some_and(|m| m.state == StaffState::Working)
    });
    assert_eq!(member(&app, janitor).unwrap().job, Some(JobKind::CleanTile));
    // Broke at midnight.
    app.world_mut().resource_mut::<Wallet>().balance = Money::ZERO;
    let midnight = protocol::clock::TICKS_PER_DAY * 3 / 4;
    set_tick(&mut app, midnight - 1);
    for _ in 0..3 {
        tick(&mut app);
    }
    assert!(staff_of(&app, janitor).unwrap().is_unpaid());
    assert_eq!(member(&app, janitor).unwrap().state, StaffState::Unpaid);
    assert_eq!(
        status(&app, janitor).unwrap().thought,
        Some(Thought::Unpaid)
    );
    assert_eq!(
        job_state(&app, job),
        Some(JobState::Open),
        "the job went back"
    );
    assert!(app.world().resource::<StaffRoster>().unpaid);
    for _ in 0..50 {
        tick(&mut app);
        assert_eq!(member(&app, janitor).unwrap().state, StaffState::Unpaid);
        assert_ne!(job_state(&app, job), Some(JobState::Claimed));
    }
    // Money comes in: they are paid and get back to work.
    app.world_mut().resource_mut::<Wallet>().balance = Money::credits(1000);
    tick(&mut app);
    assert!(!staff_of(&app, janitor).unwrap().is_unpaid());
    assert!(app.world().resource::<Ledger>().all_time.wages > Money::ZERO);
    run_until(&mut app, 600, "working again", |app| {
        member(app, janitor).is_some_and(|m| m.state == StaffState::Working)
    });
    assert_eq!(job_state(&app, job), Some(JobState::Claimed));
}

#[test]
fn staff_take_and_finish_jobs_of_their_own_role_only() {
    let mut app = test_app();
    let janitor = hire(&mut app, StaffRole::Janitor).unwrap();
    let tech = hire(&mut app, StaffRole::Technician).unwrap();
    let clean = post_job(&mut app, JobKind::CleanTile, 20, 20, 30);
    let bin = post_job(&mut app, JobKind::EmptyBin, 24, 20, 30);
    let repair = post_job(&mut app, JobKind::Repair, 22, 26, 30);
    drain_finished(&mut app);
    let mut done = Vec::new();
    let mut working = [false; 2];
    run_until(&mut app, 3000, "all three done", |app| {
        done.extend(drain_finished(app));
        for (i, who) in [janitor, tech].into_iter().enumerate() {
            if status(app, who).is_some_and(|s| s.activity == Activity::Working) {
                working[i] = true;
            }
        }
        done.len() == 3
    });
    assert_eq!(working, [true, true]);
    for finished in &done {
        let expected = if finished.id == repair { tech } else { janitor };
        assert_eq!(finished.worker, Some(expected), "{:?}", finished.spec.kind);
        assert!(StaffRole::ALL.iter().any(|r| r.does(finished.spec.kind)));
    }
    for id in [clean, bin, repair] {
        assert_eq!(job_state(&app, id), Some(JobState::Done));
    }
    // Working tired them, a little.
    assert!(staff_of(&app, janitor).unwrap().fatigue > 0.0);
    // With nothing to do they wait about.
    run_until(&mut app, 100, "idle", |app| {
        member(app, janitor).is_some_and(|m| m.state == StaffState::Idle)
            && matches!(task(app, janitor), Some(Task::WaitForWork { .. }))
    });
}

#[test]
fn tired_staff_take_a_break() {
    // On a bench, if there is one.
    let mut app = test_app();
    place(&mut app, "bench", 9, 9, 0);
    let janitor = hire(&mut app, StaffRole::Janitor).unwrap();
    run_until(&mut app, 600, "settled", |app| {
        matches!(task(app, janitor), Some(Task::WaitForWork { .. }))
    });
    app.world_mut().get_mut::<Staff>(janitor).unwrap().fatigue = 90.0;
    post_job(&mut app, JobKind::CleanTile, 12, 12, 30);
    run_until(&mut app, 600, "sitting down", |app| {
        matches!(task(app, janitor), Some(Task::Rest { .. }))
    });
    assert_eq!(member(&app, janitor).unwrap().state, StaffState::OnBreak);
    assert_eq!(status(&app, janitor).unwrap().activity, Activity::Resting);
    run_until(&mut app, 600, "back to work", |app| {
        matches!(
            task(app, janitor),
            Some(Task::GoWork { .. } | Task::Work { .. })
        )
    });
    assert!(staff_of(&app, janitor).unwrap().fatigue <= tuning::RESTED_FATIGUE + 1.0);

    // At the locker, if there is no bench.
    let mut app = test_app();
    place(&mut app, "staff_locker", 30, 30, 0);
    let janitor = hire(&mut app, StaffRole::Janitor).unwrap();
    // Sent off on a job first, so the break starts away from the locker.
    post_job(&mut app, JobKind::CleanTile, 40, 40, 20);
    run_until(&mut app, 600, "working", |app| {
        matches!(task(app, janitor), Some(Task::Work { .. }))
    });
    app.world_mut().get_mut::<Staff>(janitor).unwrap().fatigue = 95.0;
    run_until(&mut app, 600, "a break at the locker", |app| {
        matches!(task(app, janitor), Some(Task::Break))
    });
    let at = motion(&app, janitor).unwrap().pos;
    assert!(
        at.distance(Vec3::new(30.5, 0.0, 31.5)) < 2.5,
        "by the locker: {at}"
    );
    run_until(&mut app, 600, "rested", |app| {
        !matches!(task(app, janitor), Some(Task::Break))
    });
    assert!(staff_of(&app, janitor).unwrap().fatigue <= tuning::RESTED_FATIGUE);
}

#[test]
fn new_staff_start_at_a_locker_and_wait_there() {
    let mut app = test_app();
    place(&mut app, "staff_locker", 30, 30, 0);
    let locker = {
        let world = app.world();
        let object = world
            .resource::<ObjectIndex>()
            .iter()
            .next()
            .map(|(_, o)| o.clone())
            .unwrap();
        world
            .resource::<ModelMetas>()
            .object_socket(&object, "use")
            .map_or(object.center(), |pose| pose.pos)
    };
    let first = hire(&mut app, StaffRole::Janitor).unwrap();
    let second = hire(&mut app, StaffRole::Technician).unwrap();
    for who in [first, second] {
        let at = motion(&app, who).unwrap().pos;
        assert!(at.distance(locker) < 2.0, "starts at the locker: {at}");
    }
    assert_ne!(
        motion(&app, first).unwrap().pos,
        motion(&app, second).unwrap().pos,
        "not on top of each other"
    );
    run_until(&mut app, 100, "waiting", |app| {
        [first, second]
            .iter()
            .all(|&p| member(app, p).is_some_and(|m| m.state == StaffState::Idle))
    });
    for _ in 0..200 {
        tick(&mut app);
    }
    for who in [first, second] {
        assert!(motion(&app, who).unwrap().pos.distance(locker) < 2.5);
    }
}

#[test]
fn without_a_locker_staff_walk_in_from_the_site_edge() {
    let mut app = test_app();
    place(&mut app, "drink_cabinet", 100, 20, 0);
    let janitor = hire(&mut app, StaffRole::Janitor).unwrap();
    let start = motion(&app, janitor).unwrap().pos;
    let site = app.world().resource::<protocol::site::Site>().clone();
    // The nearest edge to (100, 20) is the north one, z = 0.
    assert_eq!(TilePos::from_world(start, 0), TilePos::new(100, 0, 0));
    assert!(site.contains(TilePos::from_world(start, 0)));
    assert_eq!(member(&app, janitor).unwrap().state, StaffState::Arriving);
    run_until(&mut app, 600, "walked in", |app| {
        member(app, janitor).is_some_and(|m| m.state == StaffState::Idle)
    });
    let at = motion(&app, janitor).unwrap().pos;
    assert!(
        at.distance(Vec3::new(100.5, 0.0, 21.3)) < 1.5,
        "at the cabinet: {at}"
    );
}

#[test]
fn firing_mid_job_reopens_it() {
    let mut app = test_app();
    let janitor = hire(&mut app, StaffRole::Janitor).unwrap();
    let job = post_job(&mut app, JobKind::CleanTile, 25, 25, 2000);
    run_until(&mut app, 1500, "working", |app| {
        matches!(task(app, janitor), Some(Task::Work { .. }))
    });
    for _ in 0..10 {
        tick(&mut app);
    }
    let id = member(&app, janitor).unwrap().id;
    command(&mut app, StaffCommand::Fire { staff: id });
    tick(&mut app);
    tick(&mut app);
    assert_eq!(job_state(&app, job), Some(JobState::Open));
    let progress = app
        .world()
        .resource::<JobBoard>()
        .job(job)
        .unwrap()
        .progress;
    assert!(progress > 0, "work done so far is kept");
    run_until(&mut app, 1500, "gone", |app| {
        app.world().get_entity(janitor).is_err()
    });
}

// ---------------------------------------------------------------------------
// Setting staff down: hiring onto a tile and moving them

fn hire_at(app: &mut App, role: StaffRole, tile: TilePos) -> Option<Entity> {
    let before = staff::roster_of(app.world_mut()).len();
    command(app, StaffCommand::HireAt { role, tile });
    app.world_mut().flush();
    let roster = staff::roster_of(app.world_mut());
    (roster.len() > before).then(|| roster.last().unwrap().0)
}

fn rejections(app: &mut App) -> Vec<String> {
    app.world_mut()
        .resource_mut::<Messages<protocol::feedback::CommandRejected>>()
        .drain()
        .map(|rejected| rejected.reason)
        .collect()
}

#[test]
fn hiring_onto_a_tile_sets_them_down_there_and_charges_the_fee() {
    let mut app = test_app();
    let fee = app
        .world()
        .resource::<GameData>()
        .staff(StaffRole::Janitor)
        .unwrap()
        .hire_fee;
    let before = balance(&app);
    let tile = TilePos::new(30, 12, 0);
    let janitor = hire_at(&mut app, StaffRole::Janitor, tile).expect("hired");
    assert!(rejections(&mut app).is_empty());
    assert_eq!(balance(&app), before - fee);
    assert_eq!(app.world().resource::<Ledger>().today.hiring, fee);
    let at = motion(&app, janitor).unwrap();
    assert!(at.pos.distance(tile.center()) < 0.2, "on the tile: {}", at.pos);
    assert_eq!(at.heading, staff::DROP_YAW);
    // Already where they are going: no walk in from the edge.
    assert_eq!(member(&app, janitor).unwrap().state, StaffState::Idle);
    assert_eq!(staff_of(&app, janitor).unwrap().arrival, None);
    assert_eq!(app.world().get::<Worker>(janitor).unwrap().tile, tile);
    // With no work and no locker they wait about where they were put.
    for _ in 0..30 {
        tick(&mut app);
    }
    let pos = motion(&app, janitor).unwrap().pos;
    assert!(pos.distance(tile.center()) < 0.5, "still there: {pos}");
    assert_ne!(member(&app, janitor).unwrap().state, StaffState::Arriving);
}

#[test]
fn hiring_onto_a_bad_tile_or_without_the_fee_is_refused_and_costs_nothing() {
    let mut app = test_app();
    // A cabinet stands on one tile, and a box of walls shuts in others.
    place(&mut app, "drink_cabinet", 40, 40, 0);
    wall(&mut app, (50, 50), (53, 50));
    wall(&mut app, (53, 50), (53, 53));
    wall(&mut app, (53, 53), (50, 53));
    wall(&mut app, (50, 53), (50, 50));
    tick(&mut app);
    rejections(&mut app);
    let before = balance(&app);
    for (tile, why) in [
        (TilePos::new(-1, 5, 0), "off the site"),
        (TilePos::new(40, 40, 0), "can't stand"),
        (TilePos::new(51, 51, 0), "shut off"),
    ] {
        assert_eq!(hire_at(&mut app, StaffRole::Janitor, tile), None);
        let refused = rejections(&mut app);
        assert_eq!(refused.len(), 1, "{tile:?}");
        assert!(refused[0].contains(why), "{tile:?}: {}", refused[0]);
        assert_eq!(balance(&app), before, "nothing charged for {tile:?}");
    }
    // A good tile with too little money.
    let fee = app
        .world()
        .resource::<GameData>()
        .staff(StaffRole::Janitor)
        .unwrap()
        .hire_fee;
    app.world_mut().resource_mut::<Wallet>().balance = fee - Money::credits(1);
    assert_eq!(
        hire_at(&mut app, StaffRole::Janitor, TilePos::new(30, 12, 0)),
        None
    );
    let refused = rejections(&mut app);
    assert_eq!(refused.len(), 1);
    assert!(refused[0].contains("Not enough money"), "{}", refused[0]);
    assert_eq!(balance(&app), fee - Money::credits(1));
    assert!(staff::roster_of(app.world_mut()).is_empty());
}

#[test]
fn moving_staff_sets_them_down_and_sends_their_job_back() {
    let mut app = test_app();
    let janitor = hire_at(&mut app, StaffRole::Janitor, TilePos::new(20, 20, 0)).unwrap();
    let job = post_job(&mut app, JobKind::CleanTile, 25, 25, 5000);
    run_until(&mut app, 1500, "working", |app| {
        matches!(task(app, janitor), Some(Task::Work { .. }))
    });
    assert_eq!(job_state(&app, job), Some(JobState::Claimed));
    let id = member(&app, janitor).unwrap().id;
    let target = TilePos::new(60, 30, 0);
    command(&mut app, StaffCommand::Move { staff: id, tile: target });
    assert!(rejections(&mut app).is_empty());
    let at = motion(&app, janitor).unwrap();
    assert!(at.pos.distance(target.center()) < 0.5, "moved: {}", at.pos);
    assert!(!at.moving);
    assert_eq!(job_state(&app, job), Some(JobState::Open), "the job went back");
    assert_eq!(staff_of(&app, janitor).unwrap().job, None);
    assert_eq!(app.world().get::<Worker>(janitor).unwrap().tile, target);
    assert!(app.world().get::<Walker>(janitor).unwrap().goal.is_none());
    // They decide afresh from there, and walk back to the work.
    run_until(&mut app, 1500, "working again", |app| {
        matches!(task(app, janitor), Some(Task::Work { .. }))
    });
    assert_eq!(job_state(&app, job), Some(JobState::Claimed));

    // A bad tile is refused and they stay put.
    let here = motion(&app, janitor).unwrap().pos;
    command(
        &mut app,
        StaffCommand::Move {
            staff: id,
            tile: TilePos::new(-3, 30, 0),
        },
    );
    assert_eq!(rejections(&mut app).len(), 1);
    assert!(motion(&app, janitor).unwrap().pos.distance(here) < 0.5);
}

#[test]
fn staff_who_have_been_let_go_cannot_be_moved() {
    let mut app = test_app();
    let janitor = hire_at(&mut app, StaffRole::Janitor, TilePos::new(20, 20, 0)).unwrap();
    let id = member(&app, janitor).unwrap().id;
    command(&mut app, StaffCommand::Fire { staff: id });
    tick(&mut app);
    rejections(&mut app);
    let here = motion(&app, janitor).unwrap().pos;
    command(
        &mut app,
        StaffCommand::Move {
            staff: id,
            tile: TilePos::new(40, 20, 0),
        },
    );
    let refused = rejections(&mut app);
    assert_eq!(refused.len(), 1);
    assert!(refused[0].contains("let go"), "{}", refused[0]);
    assert!(motion(&app, janitor).unwrap().pos.distance(here) < 0.5);
    assert!(staff_of(&app, janitor).unwrap().fired);
    // Nobody of that number at all.
    command(
        &mut app,
        StaffCommand::Move {
            staff: StaffId(999),
            tile: TilePos::new(40, 20, 0),
        },
    );
    assert_eq!(rejections(&mut app).len(), 1);
}

fn paint_queue(app: &mut App, message: protocol::peons::QueuePaint) {
    app.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message,
    });
    app.update();
}

#[test]
fn painted_queue_is_ordered_editable_and_stops_at_new_walls() {
    use protocol::peons::{QueueLanes, QueuePaint};
    let mut app = test_app();
    place(&mut app, "drink_cabinet", 12, 10, 2);
    let shop = cabinet(&app);
    let tile = |x, z| TilePos::new(x, z, 0);
    let head = tile(12, 9);
    let path = vec![head, tile(12, 8), tile(13, 8), tile(13, 9)];
    paint_queue(&mut app, QueuePaint::Paint(path.clone()));
    paint_queue(&mut app, QueuePaint::Paint(vec![tile(12, 8), tile(14, 8)]));
    paint_queue(&mut app, QueuePaint::Paint(vec![tile(14, 9), tile(13, 9)]));
    assert_eq!(app.world().resource::<QueueLanes>().0[&head], path);
    paint_queue(&mut app, QueuePaint::Paint(vec![tile(13, 8), tile(14, 8)]));
    let slots = |app: &App| {
        let w = app.world();
        let broken = HashSet::default();
        let mut world = Surroundings::new(
            0,
            w.resource(),
            w.resource(),
            w.resource(),
            w.resource(),
            &broken,
        );
        world.lanes = w.get_resource();
        queue::line_slots(&world, world.index.get(shop).unwrap())
    };
    assert_eq!(slots(&app)[3].pos, tile(14, 8).center());
    let saved = ::save::format::read_file(&::save::save_bytes(app.world_mut()).unwrap()).unwrap();
    let mut loaded = test_app();
    ::save::restore(loaded.world_mut(), &saved).unwrap();
    assert_eq!(
        loaded.world().resource::<QueueLanes>(),
        app.world().resource::<QueueLanes>()
    );
    wall(&mut app, (13, 8), (13, 9));
    assert_eq!(slots(&app).len(), 2);
    paint_queue(&mut app, QueuePaint::Erase(tile(13, 8)));
    assert!(app.world().resource::<QueueLanes>().0.is_empty());
}

#[test]
fn customers_take_painted_places_and_turn_away_when_full() {
    use protocol::peons::QueuePaint;
    let mut app = test_app();
    place(&mut app, "drink_cabinet", 12, 10, 2);
    stock_everything(&mut app, None);
    let shop = cabinet(&app);
    let tile = |x, z| TilePos::new(x, z, 0);
    let path = vec![tile(12, 9), tile(13, 9), tile(13, 8)];
    paint_queue(&mut app, QueuePaint::Paint(path.clone()));
    let first = crew(&mut app, 90, 0).1;
    run_until(&mut app, 300, "first buyer", |app| {
        matches!(task(app, first), Some(Task::Buy { .. }))
    });
    if let Task::Buy { until, .. } = &mut app.world_mut().get_mut::<Brain>(first).unwrap().task {
        *until = u64::MAX;
    }
    for _ in 0..3 {
        crew(&mut app, 90, 0);
    }
    run_until(&mut app, 250, "customers standing on the bend", |app| {
        let line = &app.world().resource::<Claims>().queues[&shop];
        assert!(line.len() <= path.len());
        line.len() == 3
            && line[1..].iter().zip(&path[1..]).all(|(&entity, tile)| {
                motion(app, entity)
                    .is_some_and(|m| m.pos.distance(tile.center()) < 0.01 && !m.moving)
            })
    });
    let last = app.world().resource::<Claims>().queues[&shop][2];
    if let Task::Buy { until, .. } = &mut app.world_mut().get_mut::<Brain>(first).unwrap().task {
        *until = 0;
    }
    run_until(&mut app, 80, "customer moving up around the bend", |app| {
        motion(app, last).is_some_and(|m| m.pos.distance(path[1].center()) < 0.05)
    });
}

#[test]
fn a_walker_passes_a_stationary_customer_with_clearance() {
    let app = test_app();
    let nav = app.world().resource::<NavGrid>();
    let mut pos = TilePos::new(7, 8, 0).center();
    let other = pos + Vec3::X * 1.5;
    let target = pos + Vec3::X * 4.0;
    let crowd = crowd::Crowd::from_walkers([(1, other)].into_iter());
    crowd.current.set(2);
    let mut closest = f32::MAX;
    for _ in 0..90 {
        let delta = target - pos;
        if delta.length() <= 0.12 {
            break;
        }
        pos = crowd.advance(pos, delta.normalize(), 0.12, target, nav);
        closest = closest.min(pos.distance(other));
    }
    assert!(closest >= 0.42, "closest approach {closest}");
    assert!(pos.distance(target) <= 0.12);
}
