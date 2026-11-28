//! Starting scenarios, applied once when the world is created: every kind
//! of starting condition, the empty lot left as it was, a scenario applied
//! exactly once, a bad scenario refused naming its step, and two servers
//! starting the same scenario starting the same world.
//!
//! ```text
//! cargo test -p sim --test scenario_setup -- --nocapture
//! ```

use bevy::prelude::*;
use sim::SimPlugins;
use sim::build::{ObjectIndex, ObjectKey};
use sim::fields::Fields;
use sim::grid::{Grid, Layer};
use sim::protocol::build::PlacedObject;
use sim::protocol::clock::GameClock;
use sim::protocol::coords::TilePos;
use sim::protocol::defs::GameData;
use sim::protocol::economy::{Ledger, Money, PortSettings, Stock, Wallet};
use sim::protocol::fields::FieldKind;
use sim::protocol::grime::Bin;
use sim::protocol::guide::GuideState;
use sim::protocol::jobs::StaffRole;
use sim::protocol::peons::StaffRoster;
use sim::protocol::pests::Nest;
use sim::protocol::scenario::{ScenarioBuild, ScenarioDef, ScenarioInfo, StartCondition};
use sim::protocol::site::Site;
use sim::protocol::wear::{Breakdown, Condition, OutOfOrder};
use sim::scenario::{StartingScenario, apply_scenario};

/// A server app that will start `choice`, with `edit` applied to the data
/// first. Startup has not run yet.
fn unstarted(choice: StartingScenario, edit: impl FnOnce(&mut GameData)) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, SimPlugins));
    app.insert_resource(choice);
    edit(&mut app.world_mut().resource_mut::<GameData>());
    app.finish();
    app.cleanup();
    app
}

/// As [`unstarted`], started: one frame.
fn started(choice: StartingScenario, edit: impl FnOnce(&mut GameData)) -> App {
    let mut app = unstarted(choice, edit);
    app.update();
    app
}

fn anchor(app: &App) -> TilePos {
    let site = app.world().resource::<Site>();
    TilePos::new(
        site.start_focus.0.floor() as i32,
        site.start_focus.1.floor() as i32,
        0,
    )
}

fn at(app: &App, x: i32, z: i32) -> TilePos {
    anchor(app).offset(x, z)
}

fn entity_at(app: &App, x: i32, z: i32) -> Entity {
    app.world()
        .resource::<ObjectIndex>()
        .top_at(at(app, x, z))
        .unwrap_or_else(|| panic!("an object at ({x}, {z})"))
}

fn object(id: &str, x: i32, z: i32, turns: u8) -> ScenarioBuild {
    ScenarioBuild::Object {
        object: id.into(),
        at: (x, z),
        turns,
        level: 0,
    }
}

/// A small scenario that uses every kind of starting condition.
fn sampler() -> ScenarioDef {
    ScenarioDef {
        id: "sampler".into(),
        name: "Sampler".into(),
        intro: "One of everything.".into(),
        build: vec![
            ScenarioBuild::Floor {
                floor: "concrete".into(),
                from: (0, 0),
                to: (5, 3),
                level: 0,
            },
            ScenarioBuild::Walls {
                wall: "corrugated".into(),
                from: (0, 0),
                to: (6, 0),
                level: 0,
            },
            object("drink_cabinet", 0, 1, 1),
            object("food_cabinet", 0, 2, 1),
            object("trash_bin", 5, 3, 0),
            object("fuel_tank", 10, 0, 0),
        ],
        conditions: vec![
            StartCondition::Stock {
                at: (0, 1),
                level: 0,
                good: "sludge_fizz".into(),
                units: Some(7),
                price: Some(2.0),
                auto_restock: Some(false),
            },
            StartCondition::Stock {
                at: (11, 1),
                level: 0,
                good: "hyperdiesel".into(),
                units: Some(60),
                price: None,
                auto_restock: Some(false),
            },
            StartCondition::Grime {
                from: (1, 1),
                to: (4, 2),
                level: 0,
                amount: 100,
                vary: 10,
            },
            StartCondition::Litter {
                from: (1, 1),
                to: (5, 3),
                level: 0,
                pieces: 3,
                every: 2,
            },
            StartCondition::BinFill {
                at: (5, 3),
                level: 0,
                fill: 9,
            },
            StartCondition::Wear {
                at: (0, 1),
                level: 0,
                wear: 45,
            },
            StartCondition::Broken {
                at: (0, 3),
                level: 0,
                reason: "is full of bees".into(),
            },
            StartCondition::Nest {
                at: (3, 6),
                level: 0,
                pest: "scuttler".into(),
                population: 9,
                discovered: true,
            },
            StartCondition::Nest {
                at: (-6, 6),
                level: 0,
                pest: "scuttler".into(),
                population: 4,
                discovered: false,
            },
            StartCondition::Staff {
                role: StaffRole::Janitor,
                count: 2,
            },
            StartCondition::ResearchPoints(12.5),
            StartCondition::LandingFee(Money::credits(35)),
        ],
        wallet: Some(Money::credits(1234)),
    }
}

fn with_sampler(data: &mut GameData) {
    data.scenarios.scenarios.push(sampler());
}

#[test]
fn the_empty_lot_is_as_it_always_was() {
    // A bare simulation app: the empty lot, no guide.
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, SimPlugins));
    app.finish();
    app.cleanup();
    app.update();
    let world = app.world();
    assert_eq!(world.resource::<ObjectIndex>().len(), 0, "nothing built");
    assert_eq!(world.resource::<Grid>().count(Layer::Floor), 0);
    assert_eq!(world.resource::<Fields>().total(FieldKind::Grime), 0);
    assert_eq!(world.resource::<Wallet>().balance, Money::credits(15_000));
    assert_eq!(world.resource::<Ledger>().all_time, Default::default());
    let info = world.resource::<ScenarioInfo>();
    assert_eq!(info.id, "empty");
    assert!(info.applied);
    assert!(!info.intro.is_empty(), "the empty lot has its introduction");
    assert!(
        world.get_resource::<GuideState>().is_none(),
        "no guide by default"
    );
    // The empty lot with the guide is still empty.
    let app = started(StartingScenario::empty_lot(), |_| {});
    assert_eq!(app.world().resource::<ObjectIndex>().len(), 0);
    assert!(app.world().get_resource::<GuideState>().is_some());
}

#[test]
fn every_kind_of_starting_condition() {
    let mut app = started(
        StartingScenario::new_game("sampler").with_guide(false),
        with_sampler,
    );
    let data = app.world().resource::<GameData>().clone();
    assert_eq!(app.world().resource::<ObjectIndex>().len(), 4);
    assert_eq!(app.world().resource::<Grid>().count(Layer::Floor), 24);
    assert_eq!(app.world().resource::<Grid>().count(Layer::WallNorth), 6);

    // Stock: units, price as a multiple of fair, auto-restock.
    let cabinet = entity_at(&app, 0, 1);
    let stock = app.world().get::<Stock>(cabinet).unwrap();
    let fizz = stock.slot("sludge_fizz").unwrap();
    assert_eq!(fizz.units, 7);
    assert_eq!(
        fizz.price,
        data.good("sludge_fizz").unwrap().fair_price.scaled(2.0)
    );
    assert!(!fizz.auto_restock);
    let nectar = stock.slot("nebula_nectar").unwrap();
    assert_eq!(nectar.units, 0, "left as a new cabinet has it");
    assert!(nectar.auto_restock);
    let tank = app.world().get::<Stock>(entity_at(&app, 11, 1)).unwrap();
    assert_eq!(tank.slots[0].units, 60);
    assert!(!tank.slots[0].auto_restock);

    // Grime and litter, painted by position.
    let fields = app.world().resource::<Fields>();
    for x in 1..=4 {
        for z in 1..=2 {
            let grime = fields.get(FieldKind::Grime, at(&app, x, z));
            assert!((90..=110).contains(&grime), "grime {grime} at ({x}, {z})");
        }
    }
    assert_eq!(
        fields.get(FieldKind::Grime, at(&app, 5, 3)),
        0,
        "outside the rectangle"
    );
    let littered = fields.count(FieldKind::Litter);
    assert!(
        (4..=16).contains(&littered),
        "litter on {littered} of 15 tiles"
    );
    assert_eq!(fields.total(FieldKind::Litter), littered as u64 * 3);

    // A bin's fill.
    assert_eq!(
        app.world().get::<Bin>(entity_at(&app, 5, 3)).unwrap().fill,
        9
    );

    // Wear, and a breakdown with its reason.
    assert_eq!(app.world().get::<Condition>(cabinet).unwrap().wear, 45);
    let food = entity_at(&app, 0, 3);
    assert!(app.world().get::<OutOfOrder>(food).is_some());
    assert_eq!(
        app.world().get::<Breakdown>(food).unwrap().reason,
        "is full of bees"
    );
    assert!(app.world().get::<sim::wear::Upkeep>(food).unwrap().broken);

    // Nests, one found and one not.
    let world = app.world_mut();
    let mut nests: Vec<Nest> = world.query::<&Nest>().iter(world).cloned().collect();
    nests.sort_by_key(|n| n.population);
    assert_eq!(nests.len(), 2);
    assert_eq!((nests[0].population, nests[0].discovered), (4, false));
    assert_eq!((nests[1].population, nests[1].discovered), (9, true));
    assert_eq!(nests[1].tile, at(&app, 3, 6));

    // Research points and the landing fee.
    assert_eq!(app.world().resource::<sim::research::Lab>().points, 12.5);
    assert_eq!(
        app.world().resource::<PortSettings>().landing_fee,
        Money::credits(35)
    );

    // Staff on the payroll, free: the wallet is the scenario's and the
    // books are empty before the first tick.
    assert_eq!(
        app.world().resource::<Wallet>().balance,
        Money::credits(1234)
    );
    let ledger = app.world().resource::<Ledger>();
    assert_eq!(ledger.all_time.hiring, Money::ZERO);
    assert_eq!(
        ledger.all_time.building,
        Money::ZERO,
        "the server builds for free"
    );
    assert_eq!(ledger.all_time.net_cash(), Money::ZERO);
    app.world_mut().run_schedule(FixedUpdate);
    let roster = app.world().resource::<StaffRoster>();
    assert_eq!(roster.count(StaffRole::Janitor), 2);
}

#[test]
fn a_scenario_is_applied_exactly_once() {
    let mut app = started(
        StartingScenario::new_game("sampler").with_guide(false),
        with_sampler,
    );
    let count = |app: &mut App| {
        let world = app.world_mut();
        world.query::<&PlacedObject>().iter(world).count()
    };
    assert_eq!(count(&mut app), 4);
    for _ in 0..50 {
        app.world_mut().run_schedule(FixedUpdate);
        app.update();
    }
    assert_eq!(count(&mut app), 4, "frames and ticks build nothing more");
    // A loaded save carries the marker: the scenario is not applied again.
    let mut app = unstarted(
        StartingScenario::new_game("sampler").with_guide(false),
        with_sampler,
    );
    app.world_mut().insert_resource(ScenarioInfo {
        id: "sampler".into(),
        name: "Sampler".into(),
        intro: String::new(),
        applied: true,
    });
    app.update();
    assert_eq!(count(&mut app), 0, "the world is left as it was");
    assert_eq!(
        app.world().resource::<Wallet>().balance,
        Money::credits(15_000)
    );
}

/// Why `def` cannot be applied to a fresh world.
fn refusal(def: ScenarioDef) -> String {
    let id = def.id.clone();
    let mut app = unstarted(StartingScenario::default(), |data| {
        data.scenarios.scenarios.push(def);
    });
    app.update();
    apply_scenario(app.world_mut(), &id)
        .expect_err("refused")
        .to_string()
}

#[test]
fn a_bad_scenario_names_its_step() {
    // Two things on one tile: the build rules refuse the second.
    let mut bad = sampler();
    bad.id = "bad".into();
    bad.build.insert(3, object("bench", 0, 1, 0));
    let message = refusal(bad);
    assert!(
        message.contains("scenario `bad`")
            && message.contains("build step 4, Object `bench` at (0, 1)")
            && message.contains("Overlaps"),
        "{message}"
    );
    // A wall run that only partly fits, across the tank, is refused too.
    let mut half = sampler();
    half.id = "half".into();
    half.build.push(ScenarioBuild::Walls {
        wall: "corrugated".into(),
        from: (9, 1),
        to: (14, 1),
        level: 0,
    });
    let message = refusal(half);
    assert!(
        message.contains("build step 7") && message.contains("in the way"),
        "{message}"
    );
    // An unknown object, and a condition on something that is not there.
    let mut unknown = sampler();
    unknown.id = "unknown".into();
    unknown.build.push(object("teapot", 20, 20, 0));
    let message = refusal(unknown);
    assert!(
        message.contains("build step 7") && message.contains("teapot"),
        "{message}"
    );
    let mut lost = sampler();
    lost.id = "lost".into();
    lost.build.clear();
    let message = refusal(lost);
    assert!(
        message.contains("condition 1, Stock of `sludge_fizz` at (0, 1)"),
        "{message}"
    );
    let mut overfull = sampler();
    overfull.id = "overfull".into();
    overfull.conditions[4] = StartCondition::BinFill {
        at: (5, 3),
        level: 0,
        fill: 200,
    };
    let message = refusal(overfull);
    assert!(
        message.contains("condition 5, BinFill at (5, 3)") && message.contains("more than"),
        "{message}"
    );
    let mut app = started(StartingScenario::default(), |_| {});
    let message = apply_scenario(app.world_mut(), "nowhere")
        .unwrap_err()
        .to_string();
    assert!(message.contains("no such scenario"), "{message}");
}

#[test]
#[should_panic(expected = "build step 4, Object `bench` at (0, 1)")]
fn a_bad_scenario_stops_the_server() {
    let mut bad = sampler();
    bad.id = "bad".into();
    bad.build.insert(3, object("bench", 0, 1, 0));
    let _ = started(StartingScenario::new_game("bad"), |data| {
        data.scenarios.scenarios.push(bad);
    });
}

#[test]
fn the_repository_scenarios_apply() {
    // Every scenario in scenarios.ron builds on the default map.
    let data = sim::content::load_game_data(&sim::content::find_assets_root().unwrap()).unwrap();
    for def in &data.scenarios.scenarios {
        let app = started(StartingScenario::new_game(def.id.clone()), |_| {});
        let info = app.world().resource::<ScenarioInfo>();
        assert_eq!(info.id, def.id);
        assert!(info.applied);
        let built = app.world().resource::<ObjectIndex>().len();
        let objects = def
            .build
            .iter()
            .filter(|b| matches!(b, ScenarioBuild::Object { .. }))
            .count();
        assert_eq!(built, objects, "{}: every object built", def.id);
        let intro_sentences = def.intro.matches(". ").count() + 1;
        assert!(
            (2..=3).contains(&intro_sentences),
            "{}: two or three sentences of introduction",
            def.id
        );
    }
}

/// What a new world holds, for comparing two of them.
#[derive(Debug, PartialEq)]
struct Start {
    objects: Vec<(ObjectKey, String)>,
    stocks: Vec<(ObjectKey, Stock)>,
    floors: usize,
    walls: (usize, usize),
    grime: Vec<(TilePos, u8)>,
    litter: Vec<(TilePos, u8)>,
    wallet: Money,
    broken: Vec<ObjectKey>,
    tick: u64,
}

fn start_of(app: &mut App) -> Start {
    let world = app.world_mut();
    let index = world.resource::<ObjectIndex>();
    let objects: Vec<(ObjectKey, String)> = index
        .iter_sorted()
        .into_iter()
        .map(|(_, o)| (ObjectKey::of(o), o.def.clone()))
        .collect();
    let keyed: Vec<(Entity, ObjectKey)> = index
        .iter_sorted()
        .into_iter()
        .map(|(e, o)| (e, ObjectKey::of(o)))
        .collect();
    let stocks = keyed
        .iter()
        .filter_map(|(e, k)| world.get::<Stock>(*e).map(|s| (*k, s.clone())))
        .collect();
    let broken = keyed
        .iter()
        .filter(|(e, _)| world.get::<OutOfOrder>(*e).is_some())
        .map(|(_, k)| *k)
        .collect();
    let fields = world.resource::<Fields>();
    let mut grime: Vec<(TilePos, u8)> = fields.nonzero(FieldKind::Grime).collect();
    grime.sort();
    let mut litter: Vec<(TilePos, u8)> = fields.nonzero(FieldKind::Litter).collect();
    litter.sort();
    let grid = world.resource::<Grid>();
    Start {
        objects,
        stocks,
        floors: grid.count(Layer::Floor),
        walls: (grid.count(Layer::WallNorth), grid.count(Layer::WallWest)),
        grime,
        litter,
        wallet: world.resource::<Wallet>().balance,
        broken,
        tick: world.resource::<GameClock>().tick,
    }
}

#[test]
fn the_same_scenario_starts_the_same_world() {
    let run = || {
        let mut app = started(StartingScenario::inherited_station(), |_| {});
        let first = start_of(&mut app);
        for _ in 0..600 {
            app.world_mut().run_schedule(FixedUpdate);
            app.update();
        }
        (first, start_of(&mut app))
    };
    let other = std::thread::spawn(run);
    let (a0, a1) = run();
    let (b0, b1) = other.join().unwrap();
    assert!(!a0.objects.is_empty() && !a0.grime.is_empty() && !a0.litter.is_empty());
    assert_eq!(a0, b0, "the same start");
    assert_eq!(a1, b1, "and the same first minute");
}
