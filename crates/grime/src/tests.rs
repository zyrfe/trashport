//! Grime on a headless server with the plugins it reads from. Peons, ships
//! and sales are spawned or written by the tests themselves, so this crate
//! needs none of `peons`, `ships` or `economy`.

use bevy::ecs::message::Messages;
use build::ObjectIndex;
use fields::Fields;
use jobs::JobBoard;
use protocol::build::{BuildCommand, FloorId};
use protocol::coords::{Rotation, TilePos, TileRect};
use protocol::economy::{Money, Sold};
use protocol::fields::FieldKind;
use protocol::grime::{
    Bin, Cleanliness, ENCRUSTED, ENCRUSTED_GRIME, GRIME_DUSTY, GRIME_FILTHY, GRIME_GRIMY,
    JobPriority, is_encrusted,
};
use protocol::jobs::{JobKind, JobState};
use protocol::peons::{ObjectUsed, Peon, PeonMotion, PeonRole};
use protocol::pests::Nest;
use protocol::research::{Effect, Factor, Modifiers};
use protocol::rooms::{QualitySource, RoomCommand, RoomId, RoomStats};
use protocol::ships::{Ship, ShipMood, ShipPhase};

use super::cleaning::{clean_spec, deep_spec, empty_spec};
use super::*;

const G: FieldKind = FieldKind::Grime;
const L: FieldKind = FieldKind::Litter;
const C: FieldKind = FieldKind::Crust;

fn server() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        content::ContentPlugin::default(),
        net::NetPlugin::default(),
        clock::ClockPlugin,
        grid::GridPlugin::default(),
        build::BuildPlugin,
        ::rooms::RoomsPlugin,
        nav::NavPlugin,
        fields::FieldsPlugin,
        jobs::JobsPlugin,
        GrimePlugin,
    ));
    app.finish();
    app.cleanup();
    app.update();
    app
}

/// Research has granted `factor` at `by`.
fn research(app: &mut App, factor: Factor, by: f32) {
    let mut modifiers = Modifiers::default();
    modifiers.apply(&Effect::Factor(factor, by));
    app.insert_resource(modifiers);
}

fn ticks(app: &mut App, n: u64) {
    for _ in 0..n {
        app.world_mut().run_schedule(FixedUpdate);
    }
}

/// Runs until just after the next job scan.
fn scan(app: &mut App) {
    loop {
        ticks(app, 1);
        if app
            .world()
            .resource::<protocol::clock::GameClock>()
            .tick
            .is_multiple_of(tuning::JOB_SCAN_TICKS)
        {
            return;
        }
    }
}

fn build(app: &mut App, command: BuildCommand) {
    app.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message: command,
    });
    app.update();
}

fn floor(app: &mut App, a: (i32, i32), b: (i32, i32)) {
    build(
        app,
        BuildCommand::PlaceFloor {
            rect: TileRect::from_corners(TilePos::new(a.0, a.1, 0), TilePos::new(b.0, b.1, 0)),
            floor: FloorId(1),
        },
    );
}

fn place(app: &mut App, def: &str, x: i32, z: i32) -> Entity {
    build(
        app,
        BuildCommand::PlaceObject {
            def: def.into(),
            origin: TilePos::new(x, z, 0),
            rotation: Rotation::default(),
        },
    );
    app.world()
        .resource::<ObjectIndex>()
        .top_at(TilePos::new(x, z, 0))
        .expect("placed")
}

fn peon(app: &mut App, species: &str, at: Vec3) -> Entity {
    app.world_mut()
        .spawn((
            Peon {
                species: species.into(),
                name: "Test".into(),
                role: PeonRole::Crew {
                    ship: Entity::PLACEHOLDER,
                },
            },
            PeonMotion {
                pos: at,
                heading: 0.0,
                moving: true,
                speed: 1.0,
            },
        ))
        .id()
}

/// Walks a peon along +X one metre a tick from `from` for `steps` tiles.
fn walk_east(app: &mut App, peon: Entity, from: Vec3, steps: i32) {
    ticks(app, 1);
    for i in 1..=steps {
        let mut motion = app.world_mut().get_mut::<PeonMotion>(peon).unwrap();
        motion.pos = from + Vec3::X * i as f32;
        ticks(app, 1);
    }
}

fn fields(app: &App) -> &Fields {
    app.world().resource::<Fields>()
}

fn grime_in(app: &App, a: (i32, i32), b: (i32, i32)) -> u32 {
    fields(app).sum_in(
        G,
        TileRect::from_corners(TilePos::new(a.0, a.1, 0), TilePos::new(b.0, b.1, 0)),
    )
}

fn board(app: &App) -> &JobBoard {
    app.world().resource::<JobBoard>()
}

fn rect(a: (i32, i32), b: (i32, i32)) -> TileRect {
    TileRect::from_corners(TilePos::new(a.0, a.1, 0), TilePos::new(b.0, b.1, 0))
}

/// Floors `a` to `b` and designates it a room of `kind`.
fn designate(app: &mut App, a: (i32, i32), b: (i32, i32), kind: &str) -> RoomId {
    floor(app, a, b);
    app.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message: RoomCommand::Designate {
            rect: rect(a, b),
            kind: kind.into(),
            name: None,
        },
    });
    app.update();
    app.world()
        .resource::<::rooms::RoomMap>()
        .at(TilePos::new(a.0, a.1, 0))
        .expect("designated")
}

// ---------------------------------------------------------------------------
// Accumulation

#[test]
fn feet_dirty_floors_by_species() {
    let mut app = server();
    floor(&mut app, (0, 0), (40, 4));
    let toad = peon(&mut app, "toad", Vec3::new(0.5, 0.0, 1.5));
    let lotl = peon(&mut app, "axolotl", Vec3::new(0.5, 0.0, 3.5));
    walk_east(&mut app, toad, Vec3::new(0.5, 0.0, 1.5), 40);
    walk_east(&mut app, lotl, Vec3::new(0.5, 0.0, 3.5), 40);
    let by_toad = grime_in(&app, (0, 1), (40, 1));
    let by_lotl = grime_in(&app, (0, 3), (40, 3));
    // 40 steps by a toad (1.5) and an axolotl (0.8).
    assert_eq!(by_toad, (40.0 * tuning::STEP_GRIME * 1.5).floor() as u32);
    assert_eq!(by_lotl, (40.0 * tuning::STEP_GRIME * 0.8).floor() as u32);
    assert!(by_toad > by_lotl, "toads are messier");
    assert_eq!(grime_in(&app, (0, 0), (40, 0)), 0, "only where they walked");

    // Standing still makes no mess.
    let before = fields(&app).total(G);
    app.world_mut().get_mut::<PeonMotion>(toad).unwrap().moving = false;
    ticks(&mut app, 50);
    assert_eq!(fields(&app).total(G), before);
}

#[test]
fn sand_holds_no_grime_but_dusts_feet() {
    let mut app = server();
    // Sand from x = 0 to 19, floor from 20 on.
    floor(&mut app, (20, 0), (40, 0));
    let walker = peon(&mut app, "bruiser", Vec3::new(0.5, 0.0, 0.5));
    walk_east(&mut app, walker, Vec3::new(0.5, 0.0, 0.5), 30);
    assert_eq!(
        grime_in(&app, (0, 0), (19, 0)),
        0,
        "the desert stays as it is"
    );
    let first = grime_in(&app, (20, 0), (23, 0));
    let next = grime_in(&app, (24, 0), (27, 0));
    assert!(
        first > next * 2,
        "dust tracked onto the first floor tiles: {first} vs {next}"
    );

    // Grime laid by hand on sand is swept away by the next scan.
    app.world_mut()
        .resource_mut::<Fields>()
        .set(G, TilePos::new(5, 5, 0), 90);
    scan(&mut app);
    assert_eq!(fields(&app).get(G, TilePos::new(5, 5, 0)), 0);
}

fn ship(pad: Entity, berth: Vec3, phase: ShipPhase) -> Ship {
    Ship {
        def: "shuttle_small".into(),
        callsign: "TEST-1".into(),
        phase,
        phase_started: 0,
        phase_ends: 40,
        pad,
        berth,
        yaw: 0.0,
        fuel_wanted: 0,
        fuel_loaded: 0,
        crew_total: 1,
        crew_ashore: 0,
        passengers_total: 0,
        passengers_ashore: 0,
        mood: ShipMood::Arriving,
        recalled: false,
        fee_paid: Money::ZERO,
    }
}

#[test]
fn exhaust_blasts_the_pad_on_touchdown_and_lift_off() {
    let mut app = server();
    let pad = place(&mut app, "landing_pad", 40, 40);
    // A floored apron east of the pad, inside the blast; sand to the west.
    floor(&mut app, (52, 44), (53, 47));
    let berth = Vec3::new(46.0, 0.3, 46.0);
    let visitor = app
        .world_mut()
        .spawn(ship(pad, berth, ShipPhase::Inbound))
        .id();
    ticks(&mut app, 1);
    app.world_mut().get_mut::<Ship>(visitor).unwrap().phase = ShipPhase::Landing;
    ticks(&mut app, 1);
    assert_eq!(fields(&app).total(G), 0, "nothing until touchdown");

    app.world_mut().get_mut::<Ship>(visitor).unwrap().phase = ShipPhase::Docked;
    ticks(&mut app, 5);
    let centre = TilePos::new(45, 45, 0);
    let after_landing = fields(&app).get(G, centre);
    assert!(
        after_landing as f32 >= tuning::EXHAUST_GRIME * 0.8,
        "the centre is scorched: {after_landing}"
    );
    assert!(fields(&app).get(G, TilePos::new(40, 40, 0)) < after_landing);
    assert!(grime_in(&app, (52, 44), (53, 47)) > 0, "the apron too");
    assert_eq!(grime_in(&app, (30, 30), (39, 60)), 0, "not the sand");
    assert_eq!(
        grime_in(&app, (40, 56), (60, 60)),
        0,
        "nothing out of reach"
    );

    app.world_mut().get_mut::<Ship>(visitor).unwrap().phase = ShipPhase::Departing;
    ticks(&mut app, 5);
    assert_eq!(fields(&app).get(G, centre), after_landing * 2);
}

// ---------------------------------------------------------------------------
// Litter and bins

fn sell(app: &mut App, buyer: Option<Entity>, good: &str, at: TilePos) {
    app.world_mut().write_message(Sold {
        buyer,
        object: Entity::PLACEHOLDER,
        good: good.into(),
        units: 1,
        at,
    });
}

#[test]
fn rubbish_goes_in_a_nearby_bin_or_on_the_ground() {
    let mut app = server();
    let bin = place(&mut app, "trash_bin", 10, 10);
    assert_eq!(
        app.world().get::<Bin>(bin),
        Some(&Bin::new(tuning::BIN_CAPACITY)),
        "a bin object gets a bin"
    );
    let near = peon(&mut app, "toad", Vec3::new(10.5, 0.0, 12.5));
    let far = peon(&mut app, "toad", Vec3::new(20.5, 0.0, 10.5));
    let shop = TilePos::new(15, 15, 0);

    sell(&mut app, Some(near), "sludge_fizz", shop);
    sell(&mut app, Some(far), "grub_roll", shop);
    sell(&mut app, None, "hyperdiesel", shop);
    ticks(&mut app, tuning::LITTER_DELAY_TICKS - 1);
    assert_eq!(app.world().get::<Bin>(bin).unwrap().fill, 0, "not yet");
    ticks(&mut app, 2);
    assert_eq!(app.world().get::<Bin>(bin).unwrap().fill, 1);
    assert_eq!(fields(&app).get(L, TilePos::new(20, 10, 0)), 1);
    assert_eq!(fields(&app).total(L), 1, "fuel makes no litter");

    // A full bin takes nothing.
    app.world_mut().get_mut::<Bin>(bin).unwrap().fill = tuning::BIN_CAPACITY;
    sell(&mut app, Some(near), "sludge_fizz", shop);
    ticks(&mut app, tuning::LITTER_DELAY_TICKS + 1);
    assert_eq!(fields(&app).get(L, TilePos::new(10, 12, 0)), 1);

    // A buyer who has gone aboard took it with them.
    sell(&mut app, Some(far), "sludge_fizz", shop);
    app.world_mut().despawn(far);
    ticks(&mut app, tuning::LITTER_DELAY_TICKS + 1);
    assert_eq!(fields(&app).total(L), 2);
}

// ---------------------------------------------------------------------------
// Jobs

#[test]
fn one_job_per_dirty_tile_dirtier_first() {
    let mut app = server();
    floor(&mut app, (0, 0), (20, 20));
    let light = TilePos::new(2, 2, 0);
    let grimy = TilePos::new(6, 2, 0);
    let filthy = TilePos::new(10, 2, 0);
    let littered = TilePos::new(14, 2, 0);
    let clean = TilePos::new(18, 2, 0);
    {
        let mut fields = app.world_mut().resource_mut::<Fields>();
        fields.set(G, light, tuning::CLEAN_AT_GRIME);
        fields.set(G, grimy, GRIME_GRIMY + 10);
        fields.set(G, filthy, GRIME_FILTHY + 40);
        fields.set(L, littered, 3);
        fields.set(G, clean, tuning::CLEAN_AT_GRIME - 1);
    }
    scan(&mut app);
    assert_eq!(board(&app).len(), 4);
    let jobs = app.world().resource::<CleaningJobs>();
    assert_eq!(jobs.tile(clean), None);
    let spec = |tile| board(&app).job(jobs.tile(tile).unwrap()).unwrap().spec;
    assert!(spec(filthy).priority > spec(grimy).priority);
    assert!(spec(grimy).priority > spec(light).priority);
    assert!(spec(littered).priority > spec(light).priority);
    assert!(spec(filthy).work > spec(light).work, "dirtier is more work");
    assert_eq!(spec(light).kind, JobKind::CleanTile);

    // Scanning again posts nothing new.
    let ids: Vec<_> = jobs.tiles.values().copied().collect();
    scan(&mut app);
    scan(&mut app);
    assert_eq!(board(&app).len(), 4);
    let again: Vec<_> = app
        .world()
        .resource::<CleaningJobs>()
        .tiles
        .values()
        .copied()
        .collect();
    assert_eq!(ids, again);

    // A tile that gets much dirtier while its job waits has the same job
    // raised in place, so nothing done on it is lost.
    let old = app.world().resource::<CleaningJobs>().tile(light).unwrap();
    app.world_mut()
        .resource_mut::<Fields>()
        .set(G, light, GRIME_FILTHY);
    scan(&mut app);
    let new = app.world().resource::<CleaningJobs>().tile(light).unwrap();
    assert_eq!(old, new, "the same job");
    assert_eq!(board(&app).state(old), Some(JobState::Open));
    assert_eq!(
        board(&app).job(new).unwrap().spec.priority,
        clean_spec(light, GRIME_FILTHY, 0).priority
    );
    assert_eq!(board(&app).len(), 4, "still one job for the tile");
}

#[test]
fn posters_use_the_shared_priority_scale() {
    let tile = TilePos::new(1, 1, 0);
    assert_eq!(
        clean_spec(tile, tuning::CLEAN_AT_GRIME, 0).priority,
        JobPriority::ROUTINE
    );
    assert_eq!(
        clean_spec(tile, GRIME_GRIMY, 0).priority,
        JobPriority::ROUTINE + 1
    );
    assert_eq!(
        clean_spec(tile, GRIME_FILTHY, 0).priority,
        JobPriority::SOON
    );
    assert_eq!(
        clean_spec(tile, 255, 200).priority,
        JobPriority::URGENT,
        "capped"
    );
    assert_eq!(deep_spec(tile, 0).priority, JobPriority::SOON);
    let object = protocol::build::PlacedObject {
        def: "trash_bin".into(),
        origin: tile,
        rotation: Rotation::default(),
        size: protocol::defs::Footprint::new(1, 1),
        layer: protocol::defs::ObjectLayer::Standard,
        owner: None,
    };
    let mut bin = Bin::new(tuning::BIN_CAPACITY);
    bin.fill = tuning::EMPTY_BIN_AT;
    assert_eq!(
        empty_spec(Entity::PLACEHOLDER, &object, &bin).priority,
        JobPriority::SOON
    );
    bin.fill = bin.capacity;
    assert_eq!(
        empty_spec(Entity::PLACEHOLDER, &object, &bin).priority,
        JobPriority::URGENT
    );
}

#[test]
fn finished_jobs_clean_tiles_and_empty_bins() {
    let mut app = server();
    floor(&mut app, (0, 0), (20, 20));
    let bin = place(&mut app, "trash_bin", 15, 15);
    let tile = TilePos::new(5, 5, 0);
    let next_door = TilePos::new(6, 5, 0);
    {
        let mut fields = app.world_mut().resource_mut::<Fields>();
        fields.set(G, tile, 200);
        fields.set(L, tile, 2);
        fields.set(G, next_door, 50);
    }
    app.world_mut().get_mut::<Bin>(bin).unwrap().fill = tuning::EMPTY_BIN_AT;
    scan(&mut app);
    let jobs = app.world().resource::<CleaningJobs>();
    let cleaning = jobs.tile(tile).unwrap();
    let emptying = jobs.bin(bin).unwrap();
    assert_eq!(
        board(&app).job(emptying).unwrap().spec.object,
        Some(bin),
        "the job names the bin"
    );
    assert!(
        app.world_mut()
            .resource_mut::<JobBoard>()
            .complete(cleaning)
    );
    assert!(
        app.world_mut()
            .resource_mut::<JobBoard>()
            .complete(emptying)
    );
    // Finished messages go out at the end of the tick and are applied at
    // the start of the next.
    ticks(&mut app, 2);
    assert_eq!(fields(&app).get(G, tile), 0);
    assert_eq!(fields(&app).get(L, tile), 0);
    assert_eq!(
        fields(&app).get(G, next_door) as u32,
        50 * (100 - tuning::CLEAN_SPLASH_PERCENT) / 100,
        "mopping splashes the neighbours clean too"
    );
    assert_eq!(app.world().get::<Bin>(bin).unwrap().fill, 0);
    scan(&mut app);
    assert!(app.world().resource::<CleaningJobs>().is_empty());
    assert!(board(&app).is_empty());
}

#[test]
fn jobs_that_no_longer_apply_are_withdrawn() {
    let mut app = server();
    floor(&mut app, (0, 0), (20, 20));
    let bin = place(&mut app, "trash_bin", 15, 15);
    let bulldozed = TilePos::new(5, 5, 0);
    let built_over = TilePos::new(8, 8, 0);
    {
        let mut fields = app.world_mut().resource_mut::<Fields>();
        fields.set(G, bulldozed, 150);
        fields.set(L, built_over, 4);
    }
    app.world_mut().get_mut::<Bin>(bin).unwrap().fill = tuning::BIN_CAPACITY;
    scan(&mut app);
    assert_eq!(board(&app).len(), 3);
    let jobs = app.world().resource::<CleaningJobs>();
    let (a, b, c) = (
        jobs.tile(bulldozed).unwrap(),
        jobs.tile(built_over).unwrap(),
        jobs.bin(bin).unwrap(),
    );

    build(
        &mut app,
        BuildCommand::RemoveFloor {
            rect: TileRect::single(bulldozed),
        },
    );
    place(&mut app, "drink_cabinet", built_over.x, built_over.z);
    build(
        &mut app,
        BuildCommand::RemoveObject {
            tile: TilePos::new(15, 15, 0),
        },
    );
    scan(&mut app);
    assert_eq!(fields(&app).get(G, bulldozed), 0, "sand holds no grime");
    assert_eq!(
        fields(&app).get(L, built_over),
        0,
        "nothing under a cabinet"
    );
    for id in [a, b, c] {
        assert_eq!(board(&app).state(id), Some(JobState::Cancelled));
    }
    assert!(board(&app).is_empty());
    assert!(app.world().resource::<CleaningJobs>().is_empty());
}

#[test]
fn litter_on_sand_still_needs_picking_up() {
    let mut app = server();
    let tile = TilePos::new(30, 30, 0);
    app.world_mut().resource_mut::<Fields>().set(L, tile, 1);
    scan(&mut app);
    assert_eq!(fields(&app).get(L, tile), 1);
    assert!(app.world().resource::<CleaningJobs>().tile(tile).is_some());
}

// ---------------------------------------------------------------------------
// Summary

#[test]
fn cleanliness_falls_with_mess() {
    let mut app = server();
    floor(&mut app, (0, 0), (19, 9));
    ticks(&mut app, tuning::SUMMARY_TICKS);
    let clean = app.world().resource::<Cleanliness>().clone();
    assert_eq!(clean.rating, 100);
    assert_eq!(clean.surface_tiles, 200);

    {
        let mut fields = app.world_mut().resource_mut::<Fields>();
        for x in 0..20 {
            fields.set(G, TilePos::new(x, 0, 0), GRIME_FILTHY);
            fields.set(G, TilePos::new(x, 1, 0), GRIME_GRIMY);
        }
        fields.set(L, TilePos::new(3, 3, 0), 5);
    }
    ticks(&mut app, tuning::SUMMARY_TICKS);
    let dirty = app.world().resource::<Cleanliness>().clone();
    assert_eq!(dirty.filthy_tiles, 20);
    assert_eq!(dirty.dirty_tiles, 40);
    assert_eq!(dirty.litter, 5);
    assert_eq!(dirty.littered_tiles, 1);
    assert!(dirty.open_jobs >= 41);
    assert!(dirty.rating < 70, "rating {}", dirty.rating);
    assert_eq!(dirty.rating, summary::rate(&dirty));
}

#[test]
fn rating_penalties() {
    let base = Cleanliness {
        surface_tiles: 1000,
        ..default()
    };
    assert_eq!(summary::rate(&base), 100);
    let filthy = Cleanliness {
        dusty_tiles: 200,
        dirty_tiles: 200,
        filthy_tiles: 200,
        ..base.clone()
    };
    assert_eq!(summary::rate(&filthy), 60, "a fifth filthy loses 40");
    let littered = Cleanliness {
        litter: 1000,
        ..base.clone()
    };
    assert_eq!(summary::rate(&littered), 60, "litter is capped");
    let bins = Cleanliness {
        full_bins: 10,
        ..base.clone()
    };
    assert_eq!(summary::rate(&bins), 88);
    let everything = Cleanliness {
        litter: 1000,
        full_bins: 10,
        dusty_tiles: 1000,
        dirty_tiles: 1000,
        filthy_tiles: 1000,
        ..base
    };
    assert_eq!(summary::rate(&everything), 0);
}

// ---------------------------------------------------------------------------
// Research

#[test]
fn research_scales_the_mess_where_it_is_made() {
    let walk = |factor: Option<f32>| {
        let mut app = server();
        if let Some(by) = factor {
            research(&mut app, Factor::GrimeBuildup, by);
        }
        floor(&mut app, (0, 0), (40, 4));
        let toad = peon(&mut app, "toad", Vec3::new(0.5, 0.0, 1.5));
        walk_east(&mut app, toad, Vec3::new(0.5, 0.0, 1.5), 40);
        let feet = grime_in(&app, (0, 1), (40, 1));
        let pad = place(&mut app, "landing_pad", 60, 60);
        let berth = Vec3::new(66.0, 0.3, 66.0);
        let visitor = app
            .world_mut()
            .spawn(ship(pad, berth, ShipPhase::Landing))
            .id();
        ticks(&mut app, 1);
        app.world_mut().get_mut::<Ship>(visitor).unwrap().phase = ShipPhase::Docked;
        ticks(&mut app, 1);
        let exhaust = fields(&app).get(G, TilePos::new(65, 65, 0));
        for _ in 0..10 {
            sell(&mut app, None, "sludge_fizz", TilePos::new(20, 20, 0));
        }
        ticks(&mut app, tuning::LITTER_DELAY_TICKS + 1);
        let litter = fields(&app).total(L);
        (feet, exhaust, litter)
    };
    let (feet, exhaust, litter) = walk(None);
    let (half_feet, half_exhaust, half_litter) = walk(Some(0.5));
    assert_eq!(feet, (40.0 * tuning::STEP_GRIME * 1.5).floor() as u32);
    assert_eq!(
        half_feet,
        (40.0 * tuning::STEP_GRIME * 1.5 * 0.5).floor() as u32
    );
    assert_eq!(
        exhaust as f32,
        (tuning::EXHAUST_GRIME * (1.0 - 0.5f32.sqrt() / tuning::EXHAUST_RADIUS)).round()
    );
    assert_eq!(
        half_exhaust as f32,
        (tuning::EXHAUST_GRIME * 0.5 * (1.0 - 0.5f32.sqrt() / tuning::EXHAUST_RADIUS)).round()
    );
    assert_eq!((litter, half_litter), (10, 5), "litter from sales too");
    // A missing `Modifiers` is neutral, and so is one that does not name it.
    let mut app = server();
    research(&mut app, Factor::WearRate, 0.5);
    floor(&mut app, (0, 0), (40, 4));
    let toad = peon(&mut app, "toad", Vec3::new(0.5, 0.0, 1.5));
    walk_east(&mut app, toad, Vec3::new(0.5, 0.0, 1.5), 40);
    assert_eq!(grime_in(&app, (0, 1), (40, 1)), feet);
}

// ---------------------------------------------------------------------------
// Rooms

#[test]
fn restrooms_get_dirty_faster_than_other_floor() {
    let mut app = server();
    floor(&mut app, (0, 0), (40, 8));
    designate(&mut app, (0, 5), (40, 8), "restroom");
    let corridor = peon(&mut app, "toad", Vec3::new(0.5, 0.0, 1.5));
    let restroom = peon(&mut app, "toad", Vec3::new(0.5, 0.0, 6.5));
    walk_east(&mut app, corridor, Vec3::new(0.5, 0.0, 1.5), 40);
    walk_east(&mut app, restroom, Vec3::new(0.5, 0.0, 6.5), 40);
    let outside = grime_in(&app, (0, 1), (40, 1));
    let inside = grime_in(&app, (0, 6), (40, 6));
    let factor = tuning::room_mess("restroom");
    assert!(factor > 2.0);
    let expected = 40.0 * tuning::STEP_GRIME * 1.5 * factor;
    assert!(
        (inside as f32 - expected).abs() <= 1.0,
        "{inside} vs {expected}"
    );
    assert!(
        inside as f32 > outside as f32 * 2.0,
        "{inside} vs {outside}"
    );

    // Using a toilet splashes too, more in a restroom than a seat outside.
    let toilet = TilePos::new(3, 6, 0);
    let bench = TilePos::new(3, 2, 0);
    let before = (fields(&app).get(G, toilet), fields(&app).get(G, bench));
    for _ in 0..20 {
        for at in [toilet, bench] {
            app.world_mut().write_message(ObjectUsed {
                object: Entity::PLACEHOLDER,
                by: Entity::PLACEHOLDER,
                at,
            });
        }
    }
    ticks(&mut app, 1);
    let splashed = fields(&app).get(G, toilet) - before.0;
    let crumbs = fields(&app).get(G, bench) - before.1;
    assert!(
        splashed as f32 >= 20.0 * tuning::USE_GRIME * factor - 1.0,
        "{splashed}"
    );
    assert!(splashed > crumbs * 2, "{splashed} vs {crumbs}");
}

#[test]
fn diners_drop_more_litter_unless_they_have_a_bin() {
    let mut app = server();
    let diner = designate(&mut app, (10, 10), (17, 17), "diner");
    let cabinet = place(&mut app, "drink_cabinet", 12, 12);
    let loose = place(&mut app, "drink_cabinet", 40, 12);
    app.update();
    let rooms = app.world().resource::<::rooms::Rooms>();
    assert_eq!(rooms.room_of_object(cabinet), Some(diner));
    assert_eq!(rooms.room_of_object(loose), None);
    let sell_at = |app: &mut App, object: Entity, at: TilePos, n: u32| {
        for _ in 0..n {
            app.world_mut().write_message(Sold {
                buyer: None,
                object,
                good: "sludge_fizz".into(),
                units: 1,
                at,
            });
        }
        ticks(app, tuning::LITTER_DELAY_TICKS + 1);
    };
    let inside = TilePos::new(14, 15, 0);
    let outside = TilePos::new(40, 14, 0);
    sell_at(&mut app, cabinet, inside, 10);
    sell_at(&mut app, loose, outside, 10);
    assert_eq!(fields(&app).get(L, outside), 10, "one piece a can outside");
    assert_eq!(
        fields(&app).get(L, inside) as f32,
        10.0 * tuning::room_litter("diner"),
        "a diner with no bin is messier"
    );

    // A bin in the diner: back to one piece a sale, and it all goes in the
    // bin, even from the far side of the room.
    let bin = place(&mut app, "trash_bin", 10, 17);
    app.update();
    let far = TilePos::new(17, 10, 0);
    assert!(far.center().distance(TilePos::new(10, 17, 0).center()) > tuning::BIN_REACH);
    let before = fields(&app).total(L);
    sell_at(&mut app, cabinet, far, 5);
    assert_eq!(fields(&app).total(L), before, "nothing on the floor");
    assert_eq!(app.world().get::<Bin>(bin).unwrap().fill, 5);
}

/// The cleanliness term of a room's quality, as the rooms crate holds it.
fn room_quality(app: &App, room: RoomId) -> i16 {
    let entity = app
        .world()
        .resource::<::rooms::Rooms>()
        .entity(room)
        .unwrap();
    app.world()
        .get::<RoomStats>(entity)
        .unwrap()
        .quality
        .cleanliness
}

/// Runs to the next room refresh and lets the rooms crate take it in.
fn refresh_rooms(app: &mut App) {
    loop {
        ticks(app, 1);
        let tick = app.world().resource::<protocol::clock::GameClock>().tick;
        if tick.is_multiple_of(tuning::ROOM_TICKS) {
            break;
        }
    }
    app.update();
}

#[test]
fn each_room_reports_its_cleanliness() {
    let mut app = server();
    let diner = designate(&mut app, (10, 10), (15, 15), "diner");
    // In another field chunk, which is how finely changes are noticed.
    let shop = designate(&mut app, (40, 10), (45, 15), "shop");
    refresh_rooms(&mut app);
    let spotless = tuning::ROOM_CLEAN_BONUS as i16;
    assert_eq!(room_quality(&app, diner), spotless);
    assert_eq!(room_quality(&app, shop), spotless);
    let state = app.world().resource::<RoomCleanliness>();
    assert_eq!(state.points(diner), Some(spotless));

    // Nothing changed: nothing is counted again, nothing sent. (Taking in
    // the first figure changed each room once.)
    refresh_rooms(&mut app);
    let counted = app.world().resource::<RoomCleanliness>().counted();
    app.world_mut()
        .resource_mut::<Messages<protocol::rooms::SetRoomQuality>>()
        .clear();
    refresh_rooms(&mut app);
    refresh_rooms(&mut app);
    assert_eq!(app.world().resource::<RoomCleanliness>().counted(), counted);
    assert!(
        app.world()
            .resource::<Messages<protocol::rooms::SetRoomQuality>>()
            .is_empty()
    );

    // Filth in the diner, and only the diner is counted again.
    {
        let mut fields = app.world_mut().resource_mut::<Fields>();
        for tile in rect((10, 10), (15, 11)).tiles() {
            fields.set(G, tile, GRIME_FILTHY);
        }
        fields.set(L, TilePos::new(12, 13, 0), 3);
    }
    refresh_rooms(&mut app);
    let state = app.world().resource::<RoomCleanliness>();
    assert_eq!(state.counted(), counted + 1, "only the room that changed");
    let counts = state.counts(diner).unwrap();
    assert_eq!((counts.tiles, counts.filthy, counts.litter), (36, 12, 3));
    let filthy = room_quality(&app, diner);
    let expected = (tuning::ROOM_CLEAN_BONUS
        - (tuning::ROOM_GRIME_SCALE * 12.0 / 36.0).min(tuning::ROOM_GRIME_MAX)
        - 3.0 * tuning::ROOM_LITTER_POINTS)
        .round() as i16;
    assert_eq!(filthy, expected);
    assert!(
        filthy <= spotless - 20,
        "a filthy diner is visibly worse: {filthy}"
    );
    assert_eq!(room_quality(&app, shop), spotless);
    let sent: Vec<_> = app
        .world_mut()
        .resource_mut::<Messages<protocol::rooms::SetRoomQuality>>()
        .drain()
        .collect();
    assert!(
        sent.iter()
            .all(|m| m.room == diner && m.source == QualitySource::Cleanliness),
        "{sent:?}"
    );

    // A full bin and a nest someone has seen count against the room too;
    // an unseen nest does not.
    let bin = place(&mut app, "trash_bin", 43, 12);
    app.world_mut().get_mut::<Bin>(bin).unwrap().fill = tuning::BIN_CAPACITY;
    let mut nest = Nest {
        pest: "scuttler".into(),
        tile: TilePos::new(40, 15, 0),
        population: 30,
        discovered: false,
    };
    let nest_entity = app.world_mut().spawn(nest.clone()).id();
    app.update();
    refresh_rooms(&mut app);
    let with_bin = room_quality(&app, shop);
    assert_eq!(with_bin, spotless - tuning::ROOM_FULL_BIN_POINTS as i16);
    nest.discovered = true;
    app.world_mut().entity_mut(nest_entity).insert(nest);
    refresh_rooms(&mut app);
    let infested = room_quality(&app, shop);
    let nest_loss = (tuning::ROOM_NEST_POINTS + 30.0 / tuning::ROOM_CRITTERS_PER_POINT)
        .min(tuning::ROOM_NEST_MAX);
    assert_eq!(infested, (with_bin as f32 - nest_loss).round() as i16);

    // Cleaning up brings the room back.
    app.world_mut().despawn(nest_entity);
    app.world_mut().get_mut::<Bin>(bin).unwrap().fill = 0;
    {
        let mut fields = app.world_mut().resource_mut::<Fields>();
        fields.clear_rect(G, rect((0, 0), (63, 63)));
        fields.clear_rect(L, rect((0, 0), (63, 63)));
    }
    refresh_rooms(&mut app);
    assert_eq!(room_quality(&app, diner), spotless);
    assert_eq!(room_quality(&app, shop), spotless);
}

// ---------------------------------------------------------------------------
// Fading and encrusting

#[test]
fn light_grime_fades_and_heavy_grime_stays() {
    let mut app = server();
    floor(&mut app, (0, 0), (10, 10));
    let faint = TilePos::new(1, 1, 0);
    let film = TilePos::new(4, 1, 0);
    let dusty = TilePos::new(2, 1, 0);
    let grimy = TilePos::new(3, 1, 0);
    {
        let mut fields = app.world_mut().resource_mut::<Fields>();
        fields.set(G, faint, 3);
        fields.set(G, film, GRIME_DUSTY - 1);
        fields.set(G, dusty, GRIME_DUSTY + 5);
        fields.set(G, grimy, GRIME_GRIMY + 5);
    }
    ticks(&mut app, tuning::DECAY_TICKS);
    assert_eq!(fields(&app).get(G, faint), 3 - tuning::DECAY_POINTS);
    assert_eq!(
        fields(&app).get(G, film),
        GRIME_DUSTY - 1 - tuning::DECAY_POINTS
    );
    assert_eq!(
        fields(&app).get(G, dusty),
        GRIME_DUSTY + 5,
        "visible dust waits for a mop"
    );
    assert_eq!(fields(&app).get(G, grimy), GRIME_GRIMY + 5);
    ticks(&mut app, tuning::DECAY_TICKS * 4);
    assert_eq!(fields(&app).get(G, faint), 0, "gone in a few hours");
    // Crust grows only on the grimy tile, an hour at a time.
    assert_eq!(fields(&app).get(C, grimy), 5);
    assert_eq!(fields(&app).get(C, dusty), 0);
}

#[test]
fn neglected_grime_encrusts_and_only_a_deep_clean_shifts_it() {
    let mut app = server();
    floor(&mut app, (0, 0), (10, 10));
    let tile = TilePos::new(5, 5, 0);
    app.world_mut()
        .resource_mut::<Fields>()
        .set(G, tile, GRIME_FILTHY);
    scan(&mut app);
    let mop = app.world().resource::<CleaningJobs>().tile(tile).unwrap();
    assert!(!app.world().resource::<CleaningJobs>().is_deep(mop));

    // Two days left alone. The mopping job nobody started is swapped for a
    // deep clean once the tile is encrusted.
    let hours = ENCRUSTED as u64;
    ticks(
        &mut app,
        hours * tuning::HOUR_TICKS + tuning::JOB_SCAN_TICKS,
    );
    assert!(is_encrusted(fields(&app).get(C, tile)));
    let jobs = app.world().resource::<CleaningJobs>();
    let deep = jobs.tile(tile).unwrap();
    assert!(jobs.is_deep(deep));
    assert_eq!(board(&app).state(mop), Some(JobState::Cancelled));
    let spec = board(&app).job(deep).unwrap().spec;
    assert_eq!(spec.kind, JobKind::CleanTile);
    assert!(
        spec.work >= clean_spec(tile, 255, 0).work * 3,
        "a deep clean is much more work: {}",
        spec.work
    );
    assert_eq!(app.world().resource::<Cleanliness>().encrusted_tiles, 1);

    // An ordinary mop that gets there first leaves the crust and the tile
    // still grimy.
    clean_tile(&mut app.world_mut().resource_mut::<Fields>(), tile);
    assert_eq!(fields(&app).get(G, tile), ENCRUSTED_GRIME);
    assert!(is_encrusted(fields(&app).get(C, tile)));
    // The deep clean does it, and scrubs the neighbours as it goes.
    let next = TilePos::new(6, 6, 0);
    {
        let mut fields = app.world_mut().resource_mut::<Fields>();
        fields.set(G, next, GRIME_FILTHY);
        fields.set(C, next, ENCRUSTED);
    }
    app.world_mut().resource_mut::<JobBoard>().complete(deep);
    ticks(&mut app, 2);
    assert_eq!(fields(&app).get(G, tile), 0);
    assert_eq!(fields(&app).get(C, tile), 0);
    assert_eq!(
        (fields(&app).get(G, next), fields(&app).get(C, next)),
        (0, 0)
    );
    scan(&mut app);
    assert!(app.world().resource::<CleaningJobs>().is_empty());
    assert!(board(&app).is_empty());
}

#[test]
fn mopping_in_time_stops_the_crust() {
    let mut app = server();
    floor(&mut app, (0, 0), (10, 10));
    let tile = TilePos::new(5, 5, 0);
    let next = TilePos::new(6, 5, 0);
    {
        let mut fields = app.world_mut().resource_mut::<Fields>();
        fields.set(G, tile, GRIME_FILTHY);
        fields.set(C, tile, ENCRUSTED - 1);
        fields.set(G, next, GRIME_FILTHY);
        fields.set(C, next, ENCRUSTED);
    }
    // Mopped an hour before it would have encrusted: crust gone with it.
    clean_tile(&mut app.world_mut().resource_mut::<Fields>(), tile);
    assert_eq!(
        (fields(&app).get(G, tile), fields(&app).get(C, tile)),
        (0, 0)
    );
    // The splash takes loose dirt off the encrusted neighbour, never below
    // what the crust holds.
    assert_eq!(
        fields(&app).get(G, next),
        ENCRUSTED_GRIME.max(GRIME_FILTHY / 2)
    );
    ticks(&mut app, tuning::HOUR_TICKS);
    assert_eq!(fields(&app).get(C, tile), 0);
    assert_eq!(fields(&app).get(C, next), ENCRUSTED + 1);
    // Bulldozing the floor takes grime and crust with it.
    build(
        &mut app,
        BuildCommand::RemoveFloor {
            rect: TileRect::single(next),
        },
    );
    scan(&mut app);
    assert_eq!(
        (fields(&app).get(G, next), fields(&app).get(C, next)),
        (0, 0)
    );
}

/// Out in the open the wind takes a little grime and litter off each tile
/// every few hours; floored tiles get nothing from it.
#[test]
fn the_wind_tidies_open_ground_but_not_floor() {
    let mut app = server();
    floor(&mut app, (0, 0), (3, 3));
    let floored = TilePos::new(1, 1, 0);
    let open = TilePos::new(10, 10, 0);
    {
        let mut fields = app.world_mut().resource_mut::<Fields>();
        for tile in [floored, open] {
            fields.set(G, tile, 90);
            fields.set(L, tile, 3);
        }
    }
    ticks(&mut app, tuning::WIND_TICKS);
    let after = |tile| (fields(&app).get(G, tile), fields(&app).get(L, tile));
    let (grime, litter) = after(open);
    assert_eq!(litter, 2, "a piece blown away");
    assert!(grime <= 90 - tuning::WIND_GRIME, "grime blown off: {grime}");
    let (grime, litter) = after(floored);
    assert_eq!((grime, litter), (90, 3), "the floor waits for a janitor");
}
