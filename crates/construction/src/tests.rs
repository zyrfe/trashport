//! Construction in a small headless app: the real build rules, grid, nav
//! and job board, with build commands sent as the server and jobs finished
//! by hand, so no staff are needed.

use super::*;
use bevy_replicon::prelude::*;
use build::{Blueprints, BuildPlugin, Construction};
use protocol::build::BuildCommand;
use protocol::coords::{Rotation, TileRect};
use protocol::jobs::JobState;

const OBJECTS: &str = r#"[
    (id: "cabinet", name: "Cabinet", category: props, footprint: (1, 1), cost: 100),
    (id: "counter", name: "Counter", category: props, footprint: (2, 1), cost: 300),
]"#;

const CONCRETE: FloorId = FloorId(1);

fn app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        content::ContentPlugin::default(),
        net::NetPlugin::default(),
        clock::ClockPlugin,
        grid::GridPlugin::default(),
        BuildPlugin,
        nav::NavPlugin,
        jobs::JobsPlugin,
        ConstructionPlugin,
    ));
    app.world_mut().resource_mut::<GameData>().objects = ron::from_str(OBJECTS).unwrap();
    app.finish();
    app.cleanup();
    app.update();
    app.insert_resource(Construction::Staffed);
    app
}

fn ticks(app: &mut App, n: u64) {
    for _ in 0..n {
        app.world_mut().run_schedule(FixedUpdate);
    }
}

/// Sends a command as the server and lets the server apply it.
fn send(app: &mut App, message: BuildCommand) {
    app.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message,
    });
    app.update();
}

fn tile(x: i32, z: i32) -> TilePos {
    TilePos::new(x, z, 0)
}

fn place(def: &str, x: i32, z: i32) -> BuildCommand {
    BuildCommand::PlaceObject {
        def: def.into(),
        origin: tile(x, z),
        rotation: Rotation::default(),
    }
}

fn floor(x0: i32, z0: i32, x1: i32, z1: i32, level: u8) -> BuildCommand {
    BuildCommand::PlaceFloor {
        rect: TileRect::from_corners(TilePos::new(x0, z0, level), TilePos::new(x1, z1, level)),
        floor: CONCRETE,
    }
}

fn blueprints(app: &mut App) -> Vec<(Entity, Blueprint, Option<BlueprintJob>)> {
    let world = app.world_mut();
    let mut query = world.query::<(Entity, &Blueprint, Option<&BlueprintJob>)>();
    let mut found: Vec<_> = query
        .iter(world)
        .map(|(e, b, j)| (e, b.clone(), j.copied()))
        .collect();
    found.sort_by_key(|(e, _, _)| *e);
    found
}

fn objects(app: &App) -> usize {
    app.world().resource::<ObjectIndex>().len()
}

/// Finishes every posted build job, as a technician would.
fn finish_all(app: &mut App) {
    let jobs: Vec<JobId> = blueprints(app)
        .into_iter()
        .filter_map(|(_, _, job)| job.map(|j| j.0))
        .collect();
    let mut board = app.world_mut().resource_mut::<JobBoard>();
    for job in jobs {
        board.complete(job);
    }
}

#[test]
fn a_placed_object_waits_for_its_technician() {
    let mut app = app();
    send(&mut app, place("cabinet", 4, 4));
    assert_eq!(objects(&app), 0, "nothing is built when ordered");
    let found = blueprints(&mut app);
    let [(entity, ref blueprint, None)] = found[..] else {
        panic!("one blueprint, not yet posted");
    };
    assert_eq!(blueprint.cost, 100);

    ticks(&mut app, tuning::READY_CHECK_TICKS);
    let job = blueprints(&mut app)[0].2.expect("a job is posted").0;
    let spec = app.world().resource::<JobBoard>().job(job).unwrap().spec;
    assert_eq!(spec.kind, JobKind::Build);
    assert_eq!(spec.work, work_ticks(&blueprint.work, app.world().resource::<GameData>()));
    // Worked from beside the cabinet, in front of it.
    assert_eq!(spec.tile, tile(4, 5));

    finish_all(&mut app);
    ticks(&mut app, 2);
    assert_eq!(objects(&app), 1, "built once the job is done");
    assert!(app.world().get_entity(entity).is_err(), "the blueprint is gone");
    assert!(app.world().resource::<Blueprints>().is_empty());
}

#[test]
fn planned_work_counts_as_built_for_new_work() {
    let mut app = app();
    send(&mut app, place("cabinet", 4, 4));
    // Overlaps the planned cabinet, so refused.
    send(&mut app, place("counter", 3, 4));
    assert_eq!(blueprints(&mut app).len(), 1);
    // Floor laid out on a tile is not laid out twice.
    send(&mut app, floor(0, 0, 1, 0, 0));
    send(&mut app, floor(0, 0, 2, 0, 0));
    let floors = blueprints(&mut app)
        .into_iter()
        .filter(|(_, b, _)| matches!(b.work, BlueprintWork::Floor { .. }))
        .count();
    assert_eq!(floors, 3, "two from the first rectangle, one new");
}

#[test]
fn upstairs_floor_waits_for_the_floor_beneath() {
    let mut app = app();
    send(&mut app, floor(0, 0, 0, 0, 0));
    // Supported by the planned ground floor, so accepted.
    send(&mut app, floor(0, 0, 0, 0, 1));
    ticks(&mut app, tuning::READY_CHECK_TICKS);
    let found = blueprints(&mut app);
    assert_eq!(found.len(), 2);
    let posted = |level: u8, found: &[(Entity, Blueprint, Option<BlueprintJob>)]| {
        found
            .iter()
            .find(|(_, b, _)| b.work.level() == level)
            .and_then(|(_, _, job)| *job)
            .is_some()
    };
    assert!(posted(0, &found));
    assert!(!posted(1, &found), "nothing to stand it on yet");

    finish_all(&mut app);
    ticks(&mut app, tuning::READY_CHECK_TICKS);
    assert!(app.world().resource::<Grid>().has_floor(tile(0, 0)));
    let found = blueprints(&mut app);
    assert_eq!(found.len(), 1);
    assert!(posted(1, &found), "posted once the ground floor is down");

    finish_all(&mut app);
    ticks(&mut app, 2);
    assert!(app.world().resource::<Grid>().has_floor(TilePos::new(0, 0, 1)));
}

#[test]
fn bulldozing_a_blueprint_calls_it_off_and_withdraws_its_job() {
    let mut app = app();
    send(&mut app, place("cabinet", 4, 4));
    ticks(&mut app, tuning::READY_CHECK_TICKS);
    let job = blueprints(&mut app)[0].2.unwrap().0;

    send(&mut app, BuildCommand::RemoveObject { tile: tile(4, 4) });
    assert!(blueprints(&mut app).is_empty());
    assert_eq!(objects(&app), 0);
    assert_eq!(
        app.world().resource::<JobBoard>().state(job),
        Some(JobState::Cancelled)
    );
}

#[test]
fn demolition_keeps_the_object_until_it_is_taken_apart() {
    let mut app = app();
    app.insert_resource(Construction::Instant);
    send(&mut app, place("cabinet", 4, 4));
    assert_eq!(objects(&app), 1);
    app.insert_resource(Construction::Staffed);

    send(&mut app, BuildCommand::RemoveObject { tile: tile(4, 4) });
    assert_eq!(objects(&app), 1, "still standing");
    assert!(matches!(
        blueprints(&mut app)[..],
        [(_, Blueprint { work: BlueprintWork::Demolish { .. }, .. }, _)]
    ));
    // As planned, the tile is free: a counter can be laid out over it, and
    // waits for the cabinet to go.
    send(&mut app, place("counter", 3, 4));
    ticks(&mut app, tuning::READY_CHECK_TICKS);
    let found = blueprints(&mut app);
    assert_eq!(found.len(), 2);
    let counter_posted = found
        .iter()
        .any(|(_, b, job)| matches!(b.work, BlueprintWork::Object { .. }) && job.is_some());
    assert!(!counter_posted, "waits for the cabinet to be taken away");

    finish_all(&mut app);
    ticks(&mut app, tuning::READY_CHECK_TICKS);
    assert_eq!(objects(&app), 0, "the cabinet is gone");
    finish_all(&mut app);
    ticks(&mut app, 2);
    let index = app.world().resource::<ObjectIndex>();
    let standing: Vec<&str> = index.iter().map(|(_, o)| o.def.as_str()).collect();
    assert_eq!(standing, ["counter"]);
}

#[test]
fn instant_construction_builds_at_once() {
    let mut app = app();
    app.insert_resource(Construction::Instant);
    send(&mut app, place("cabinet", 4, 4));
    assert_eq!(objects(&app), 1);
    assert!(blueprints(&mut app).is_empty());
}
