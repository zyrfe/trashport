//! Wear in a small headless app: the real grid, objects, fields and job
//! board, with stock put on objects and sales raised by hand so no other
//! area crate is needed.
//!
//! The objects, goods and breakdown reasons are the tests' own
//! ([`OBJECTS`], [`GOODS`], [`BREAKDOWNS`]), so retuning the shipped data
//! does not change what these tests see.

use super::*;
use protocol::coords::{Rotation, TilePos, TileRect};
use protocol::defs::ObjectLayer;
use protocol::economy::StockSlot;
use protocol::grime::{GRIME_FILTHY, JobPriority};
use protocol::jobs::JobKind;
use protocol::research::Effect;
use protocol::wear::{BreakdownDefs, RISKY_WEAR, WearCause};

/// A shelf that sells fizz, a fuel pump, a tank, a toilet that sells
/// nothing but has reasons to break, and a bench that does neither.
const OBJECTS: &str = r#"[
    (id: "shelf", name: "Shelf", category: props, footprint: (1, 1), cost: 0,
     stocks: [(good: "fizz", capacity: 12)]),
    (id: "pump", name: "Pump", category: props, footprint: (1, 1), cost: 0, kind: fuel_pump),
    (id: "tank", name: "Tank", category: props, footprint: (3, 2), cost: 0,
     stocks: [(good: "diesel", capacity: 1500)]),
    (id: "toilet", name: "Toilet", category: props, footprint: (1, 1), cost: 0,
     tags: ["toilet"]),
    (id: "bench", name: "Bench", category: props, footprint: (2, 1), cost: 0, kind: seat),
]"#;

const GOODS: &str = r#"[
    (id: "fizz", name: "Fizz", kind: Drink, unit: "can",
     wholesale: 1.00, fair_price: 2.50, default_price: 2.40),
    (id: "diesel", name: "Diesel", kind: Fuel, unit: "litre",
     wholesale: 0.50, fair_price: 1.80, default_price: 1.70),
]"#;

const BREAKDOWNS: &str = r#"(
    fallback: ["has given up"],
    objects: {
        "shelf": ["is dispensing only foam", "is humming ominously"],
        "toilet": ["is flushing upwards"],
    },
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
        WearPlugin,
    ));
    {
        let mut data = app.world_mut().resource_mut::<GameData>();
        data.objects = ron::from_str(OBJECTS).unwrap();
        data.goods = ron::from_str(GOODS).unwrap();
        data.breakdowns = ron::from_str(BREAKDOWNS).unwrap();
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

fn place(app: &mut App, def: &str, x: i32, z: i32) -> Entity {
    let size = app
        .world()
        .resource::<GameData>()
        .object(def)
        .unwrap()
        .footprint();
    let object = PlacedObject {
        def: def.into(),
        origin: TilePos::new(x, z, 0),
        rotation: Rotation::default(),
        size,
        layer: ObjectLayer::Standard,
        owner: None,
    };
    app.world_mut().spawn((object, Replicated)).id()
}

/// A drink cabinet with stock on it, as the economy would give it.
fn cabinet(app: &mut App, x: i32, z: i32) -> Entity {
    let entity = place(app, "shelf", x, z);
    let slot = StockSlot {
        good: "fizz".into(),
        units: 12,
        capacity: 12,
        price: protocol::economy::Money::credits(2),
        auto_restock: true,
        incoming: 0,
        due: None,
        cannot_afford: false,
        next_good: None,
    };
    app.world_mut()
        .entity_mut(entity)
        .insert(Stock { slots: vec![slot] });
    app.world_mut().flush();
    entity
}

fn sell(app: &mut App, object: Entity, good: &str, units: u32) {
    app.world_mut().write_message(Sold {
        buyer: None,
        object,
        good: good.into(),
        units,
        at: TilePos::new(0, 0, 0),
    });
}

fn upkeep(app: &App, entity: Entity) -> Upkeep {
    *app.world().get::<Upkeep>(entity).unwrap()
}

fn set_wear(app: &mut App, entity: Entity, wear: f32) {
    app.world_mut().get_mut::<Upkeep>(entity).unwrap().wear = wear;
}

fn repair_jobs(app: &App, entity: Entity) -> Vec<(JobId, u8, JobState)> {
    let board = app.world().resource::<JobBoard>();
    let mut jobs: Vec<_> = board
        .jobs()
        .filter(|(_, job)| job.spec.kind == JobKind::Repair && job.spec.object == Some(entity))
        .map(|(id, job)| (id, job.spec.priority, job.state))
        .collect();
    jobs.sort_by_key(|(id, ..)| *id);
    jobs
}

fn is_broken(app: &App, entity: Entity) -> bool {
    app.world().get::<OutOfOrder>(entity).is_some()
}

fn filth(app: &mut App, rect: TileRect, grime: u8) {
    let mut fields = app.world_mut().resource_mut::<Fields>();
    for tile in rect.tiles() {
        fields.set(FieldKind::Grime, tile, grime);
    }
}

// ---------------------------------------------------------------------------

#[test]
fn sellers_and_pumps_wear_and_nothing_else_does() {
    let mut app = app();
    let shelf = cabinet(&mut app, 10, 10);
    let pump = place(&mut app, "pump", 14, 10);
    let bench = place(&mut app, "bench", 18, 10);
    app.update();
    assert_eq!(
        app.world().get::<Condition>(shelf),
        Some(&Condition::default())
    );
    assert!(app.world().get::<Condition>(pump).is_some());
    assert!(app.world().get::<Condition>(bench).is_none());
    // Adding stock again does not reset wear.
    set_wear(&mut app, shelf, 30.0);
    app.world_mut().entity_mut(shelf).remove::<Stock>();
    app.world_mut().entity_mut(shelf).insert(Stock::default());
    app.world_mut().flush();
    assert_eq!(upkeep(&app, shelf).wear, 30.0);
}

#[test]
fn use_wears_objects() {
    let mut app = app();
    let shelf = cabinet(&mut app, 10, 10);
    let pump = place(&mut app, "pump", 14, 10);
    app.update();
    for _ in 0..10 {
        sell(&mut app, shelf, "fizz", 1);
    }
    // 4 litres at a time, as ships fuel.
    for _ in 0..100 {
        sell(&mut app, pump, "diesel", 4);
    }
    ticks(&mut app, 1);
    let shelf_wear = upkeep(&app, shelf).wear;
    let pump_wear = upkeep(&app, pump).wear;
    assert!(
        (shelf_wear - 10.0 * tuning::USE_WEAR).abs() < 0.01,
        "{shelf_wear}"
    );
    let litres = 400.0 / tuning::FUEL_LITRES_PER_USE;
    assert!(
        (pump_wear - litres * tuning::USE_WEAR).abs() < 0.01,
        "{pump_wear}"
    );
    assert_eq!(app.world().get::<Condition>(shelf).unwrap().wear, 10);
}

#[test]
fn age_grime_and_nests_add_wear() {
    let mut app = app();
    let clean = cabinet(&mut app, 10, 10);
    let dirty = cabinet(&mut app, 30, 10);
    let chewed = cabinet(&mut app, 50, 10);
    filth(
        &mut app,
        TileRect::from_corners(TilePos::new(29, 9, 0), TilePos::new(31, 11, 0)),
        GRIME_FILTHY,
    );
    ticks(&mut app, protocol::clock::TICKS_PER_DAY);
    let age = upkeep(&app, clean).wear;
    assert!((age - tuning::AGE_WEAR_PER_DAY).abs() < 0.1, "{age}");
    // Filth all round: wears at the filthy factor.
    let grimy = upkeep(&app, dirty).wear;
    assert!(
        (grimy - age * tuning::FILTHY_WEAR_FACTOR).abs() < 0.2,
        "{grimy} vs {age}"
    );
    assert_eq!(upkeep(&app, dirty).grime_factor, tuning::FILTHY_WEAR_FACTOR);
    // And use wears faster in filth too.
    sell(&mut app, clean, "fizz", 1);
    sell(&mut app, dirty, "fizz", 1);
    let (before_clean, before_dirty) = (upkeep(&app, clean).wear, upkeep(&app, dirty).wear);
    ticks(&mut app, 1);
    let used_clean = upkeep(&app, clean).wear - before_clean;
    let used_dirty = upkeep(&app, dirty).wear - before_dirty;
    assert!(
        used_dirty > used_clean * 1.9,
        "{used_dirty} vs {used_clean}"
    );
    // Pests chewing the cables.
    let before = upkeep(&app, chewed).wear;
    for _ in 0..5 {
        app.world_mut().write_message(WearDamage {
            object: chewed,
            milli: 1500,
            cause: WearCause::Pests,
        });
    }
    ticks(&mut app, 1);
    assert!((upkeep(&app, chewed).wear - before - 7.5).abs() < 0.05);
}

#[test]
fn breakdowns_get_likelier_with_wear() {
    // Fraction of first uses that break, at each wear, over many objects.
    let breaks_at = |wear: f32| {
        let mut app = app();
        let shelves: Vec<Entity> = (0..150).map(|i| cabinet(&mut app, 20 + i, 20)).collect();
        for &shelf in &shelves {
            set_wear(&mut app, shelf, wear);
            sell(&mut app, shelf, "fizz", 1);
        }
        ticks(&mut app, 1);
        shelves.iter().filter(|&&s| is_broken(&app, s)).count()
    };
    let low = breaks_at(RISKY_WEAR as f32 - 5.0);
    let risky = breaks_at(RISKY_WEAR as f32);
    let high = breaks_at(98.0);
    eprintln!("broke on one use, of 150: {low} at low wear, {risky} at risky, {high} near the end");
    // About 0, 4 and 51 expected.
    assert_eq!(low, 0);
    assert!(risky <= 12, "{risky}");
    assert!(high >= 30 && high > risky * 3, "{high}");
}

#[test]
fn worn_out_objects_break_by_themselves() {
    let mut app = app();
    let shelf = cabinet(&mut app, 10, 10);
    set_wear(&mut app, shelf, MAX_WEAR as f32 - 0.01);
    ticks(&mut app, tuning::UPDATE_TICKS);
    assert!(is_broken(&app, shelf));
}

#[test]
fn a_breakdown_posts_a_repair_and_the_repair_fixes_it() {
    let mut app = app();
    let shelf = cabinet(&mut app, 10, 10);
    set_wear(&mut app, shelf, MAX_WEAR as f32);
    ticks(&mut app, tuning::UPDATE_TICKS);
    assert!(is_broken(&app, shelf));
    let breakdown = app.world().get::<Breakdown>(shelf).unwrap().clone();
    let data = app.world().resource::<GameData>();
    assert!(
        data.breakdowns.reasons("shelf").contains(&breakdown.reason),
        "{breakdown:?}"
    );
    let jobs = repair_jobs(&app, shelf);
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].1, tuning::REPAIR_PRIORITY);
    assert_eq!(app.world().resource::<WearReport>().broken, 1);
    assert_eq!(app.world().resource::<WearReport>().breakdowns_today, 1);

    // A broken object is not used, so sales there change nothing.
    let before = upkeep(&app, shelf).wear;
    sell(&mut app, shelf, "fizz", 1);
    ticks(&mut app, 1);
    assert_eq!(upkeep(&app, shelf).wear, before);

    app.world_mut()
        .resource_mut::<JobBoard>()
        .complete(jobs[0].0);
    ticks(&mut app, 2);
    assert!(!is_broken(&app, shelf));
    assert!(app.world().get::<Breakdown>(shelf).is_none());
    assert!(upkeep(&app, shelf).wear < tuning::REPAIRED_WEAR + 1.0);
    assert!(repair_jobs(&app, shelf).is_empty());
    ticks(&mut app, tuning::UPDATE_TICKS);
    let report = app.world().resource::<WearReport>();
    assert_eq!((report.broken, report.repairs_today), (0, 1));
}

#[test]
fn maintenance_comes_first_and_is_never_doubled() {
    let mut app = app();
    let shelf = cabinet(&mut app, 10, 10);
    set_wear(&mut app, shelf, SERVICE_WEAR as f32 - 1.0);
    ticks(&mut app, 5);
    assert!(repair_jobs(&app, shelf).is_empty(), "not yet due");

    set_wear(&mut app, shelf, SERVICE_WEAR as f32 + 1.0);
    ticks(&mut app, 50);
    let jobs = repair_jobs(&app, shelf);
    assert_eq!(jobs.len(), 1, "one maintenance job: {jobs:?}");
    assert_eq!(jobs[0].1, tuning::SERVICE_PRIORITY);
    assert_eq!(app.world().resource::<WearReport>().needs_service, 1);

    // Serviced in time: no breakdown, wear back down.
    app.world_mut()
        .resource_mut::<JobBoard>()
        .complete(jobs[0].0);
    ticks(&mut app, 2);
    assert!(upkeep(&app, shelf).wear < tuning::SERVICED_WEAR + 1.0);
    assert!(!is_broken(&app, shelf));

    // Due again, then broken before anyone came: the same one job, raised
    // to repair priority in place.
    set_wear(&mut app, shelf, SERVICE_WEAR as f32 + 5.0);
    ticks(&mut app, 1);
    let service = repair_jobs(&app, shelf);
    assert_eq!(service.len(), 1);
    set_wear(&mut app, shelf, MAX_WEAR as f32);
    ticks(&mut app, tuning::UPDATE_TICKS);
    assert!(is_broken(&app, shelf));
    let jobs = repair_jobs(&app, shelf);
    assert_eq!(jobs.len(), 1, "{jobs:?}");
    assert_eq!(jobs[0].0, service[0].0, "the same job");
    assert_eq!(jobs[0].1, tuning::REPAIR_PRIORITY);
    assert_eq!(jobs[0].2, JobState::Open);
    ticks(&mut app, 100);
    assert_eq!(repair_jobs(&app, shelf).len(), 1);

    // Finishing it repairs the breakdown.
    app.world_mut()
        .resource_mut::<JobBoard>()
        .complete(jobs[0].0);
    ticks(&mut app, 2);
    assert!(!is_broken(&app, shelf));
    assert!(upkeep(&app, shelf).wear <= tuning::REPAIRED_WEAR);
}

#[test]
fn priorities_come_from_the_shared_scale() {
    assert_eq!(tuning::SERVICE_PRIORITY, JobPriority::ROUTINE);
    assert_eq!(tuning::REPAIR_PRIORITY, JobPriority::CRITICAL);
}

#[test]
fn research_slows_wear_from_use_and_age_but_not_damage() {
    let run = |rate: Option<f32>| {
        let mut app = app();
        if let Some(by) = rate {
            let mut modifiers = Modifiers::default();
            modifiers.apply(&Effect::Factor(Factor::WearRate, by));
            app.insert_resource(modifiers);
        }
        let used = cabinet(&mut app, 10, 10);
        let aged = cabinet(&mut app, 20, 10);
        let chewed = cabinet(&mut app, 30, 10);
        app.update();
        for _ in 0..10 {
            sell(&mut app, used, "fizz", 1);
        }
        app.world_mut().write_message(WearDamage {
            object: chewed,
            milli: 5000,
            cause: WearCause::Pests,
        });
        ticks(&mut app, 1);
        let use_wear = upkeep(&app, used).wear;
        let damage = upkeep(&app, chewed).wear;
        let before = upkeep(&app, aged).wear;
        ticks(&mut app, protocol::clock::TICKS_PER_DAY);
        let age = upkeep(&app, aged).wear - before;
        (use_wear, age, damage)
    };
    let (use_wear, age, damage) = run(None);
    let (slow_use, slow_age, slow_damage) = run(Some(0.5));
    assert!(
        (use_wear - 10.0 * tuning::USE_WEAR).abs() < 0.01,
        "{use_wear}"
    );
    assert!(
        (slow_use - use_wear * 0.5).abs() < 0.01,
        "{slow_use} vs {use_wear}"
    );
    assert!((age - tuning::AGE_WEAR_PER_DAY).abs() < 0.1, "{age}");
    assert!((slow_age - age * 0.5).abs() < 0.1, "{slow_age} vs {age}");
    assert_eq!(slow_damage, damage, "chewed cables are chewed cables");
}

#[test]
fn objects_with_reasons_of_their_own_wear_with_use() {
    let mut app = app();
    let toilet = place(&mut app, "toilet", 10, 10);
    let bench = place(&mut app, "bench", 14, 10);
    app.update();
    assert!(
        app.world().get::<Condition>(toilet).is_some(),
        "listed, so it wears"
    );
    assert!(app.world().get::<Condition>(bench).is_none());
    // A toilet is used, not sold from.
    for _ in 0..12 {
        app.world_mut().write_message(ObjectUsed {
            object: toilet,
            by: Entity::PLACEHOLDER,
            at: TilePos::new(10, 11, 0),
        });
    }
    ticks(&mut app, 1);
    assert!((upkeep(&app, toilet).wear - 12.0 * tuning::USE_WEAR).abs() < 0.01);
    // Worn out, it breaks with its own reason and gets a repair.
    set_wear(&mut app, toilet, MAX_WEAR as f32);
    ticks(&mut app, tuning::UPDATE_TICKS);
    assert!(is_broken(&app, toilet));
    assert_eq!(
        app.world().get::<Breakdown>(toilet).unwrap().reason,
        "is flushing upwards"
    );
    assert_eq!(repair_jobs(&app, toilet).len(), 1);
}

/// A fuel tank with `litres` in it, as the economy would give it.
fn tank_with(app: &mut App, x: i32, z: i32, litres: u32) -> Entity {
    let entity = place(app, "tank", x, z);
    let slot = StockSlot {
        good: "diesel".into(),
        units: litres,
        capacity: 1500,
        price: protocol::economy::Money::credits(2),
        auto_restock: true,
        incoming: 0,
        due: None,
        cannot_afford: false,
        next_good: None,
    };
    app.world_mut()
        .entity_mut(entity)
        .insert(Stock { slots: vec![slot] });
    app.world_mut().flush();
    entity
}

fn set_fuel(app: &mut App, tank: Entity, litres: u32) {
    app.world_mut().get_mut::<Stock>(tank).unwrap().slots[0].units = litres;
}

#[test]
fn tanks_wear_with_the_fuel_drawn_from_them() {
    let mut app = app();
    let tank = tank_with(&mut app, 10, 10, 1000);
    // An identical tank nobody draws from, for the wear of age.
    let idle = tank_with(&mut app, 20, 10, 1000);
    ticks(&mut app, 1);
    let start = upkeep(&app, tank).wear;
    let idle_start = upkeep(&app, idle).wear;
    // Ships fuel from it in small draws, as pumps do.
    for step in 1..=100 {
        set_fuel(&mut app, tank, 1000 - step * 4);
        ticks(&mut app, 1);
    }
    let aged = upkeep(&app, idle).wear - idle_start;
    let drawn = upkeep(&app, tank).wear - start - aged;
    let expected = 400.0 / tuning::TANK_LITRES_PER_USE * tuning::USE_WEAR;
    assert!((drawn - expected).abs() < 0.01, "{drawn} vs {expected}");
    // A pump pumping the same 400 litres wears four times as much.
    assert!(expected * 3.9 < 400.0 / tuning::FUEL_LITRES_PER_USE * tuning::USE_WEAR);
    // A delivery fills it and wears nothing.
    let before = upkeep(&app, tank).wear;
    set_fuel(&mut app, tank, 1500);
    ticks(&mut app, 1);
    assert_eq!(upkeep(&app, tank).wear, before);
    // A worn tank can break as fuel is drawn.
    set_wear(&mut app, tank, 99.0);
    let mut broke = false;
    for step in 1..=300 {
        set_fuel(&mut app, tank, 1500 - step * 4);
        ticks(&mut app, 1);
        if is_broken(&app, tank) {
            broke = true;
            break;
        }
    }
    assert!(broke, "drawing fuel from a worn-out tank broke it");
}

#[test]
fn bulldozing_withdraws_the_job() {
    let mut app = app();
    let shelf = cabinet(&mut app, 10, 10);
    set_wear(&mut app, shelf, MAX_WEAR as f32);
    ticks(&mut app, tuning::UPDATE_TICKS);
    let (id, ..) = repair_jobs(&app, shelf)[0];
    app.world_mut().despawn(shelf);
    assert_eq!(
        app.world().resource::<JobBoard>().state(id),
        Some(JobState::Cancelled)
    );
}

#[test]
fn every_seller_has_something_funny_to_say() {
    let root = content::find_assets_root().unwrap();
    let text = std::fs::read_to_string(root.join("data/breakdowns.ron")).unwrap();
    let defs: BreakdownDefs = ron::from_str(&text).unwrap();
    assert!(!defs.fallback.is_empty());
    let data = content::load_game_data(&root).unwrap();
    assert_eq!(data.breakdowns, defs);
    // The room furniture with moving parts or heat wears, and says so.
    for id in [
        "grill_unit",
        "noodle_counter",
        "toilet_stall",
        "sink_unit",
        "arcade_cabinet",
        "jukebox",
    ] {
        if data.object(id).is_some() {
            assert!(defs.wears(id), "{id} has reasons of its own");
        }
    }
    for def in &data.objects {
        if !def.stocks.is_empty() || def.kind == ObjectKind::FuelPump || defs.wears(&def.id) {
            let reasons = defs.reasons(&def.id);
            assert!(reasons.len() >= 3, "{} needs more reasons", def.id);
            for reason in reasons {
                assert!(!reason.is_empty() && reason.len() < 80, "{reason}");
                assert!(!reason.ends_with('.'), "reads after the name: {reason}");
            }
        }
    }
    assert_eq!(defs.reasons("drink_cabinet")[0], "is dispensing only foam");
}
