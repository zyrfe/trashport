//! End to end, headless: staff hired on the standard truck stop take jobs
//! from the board, walk there and do them.

use bevy::ecs::message::{MessageCursor, Messages};
use bevy::prelude::*;
use bevy_replicon::prelude::*;
use sim::SimPlugins;
use sim::build::ObjectIndex;
use sim::fields::Fields;
use sim::jobs::JobBoard;
use sim::protocol::build::BuildCommand;
use sim::protocol::coords::{Rotation, TilePos};
use sim::protocol::fields::FieldKind;
use sim::protocol::grime::Bin;
use sim::protocol::jobs::{JobFinished, JobId, JobKind, JobSpec, JobState, StaffRole};
use sim::protocol::peons::{StaffCommand, StaffMember, StaffState};

fn server() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, SimPlugins));
    app.finish();
    app.cleanup();
    app.update();
    app
}

fn command<M: Message>(app: &mut App, message: M) {
    app.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message,
    });
    app.update();
}

fn place(app: &mut App, def: &str, x: i32, z: i32, turns: u8) {
    command(
        app,
        BuildCommand::PlaceObject {
            def: def.into(),
            origin: TilePos::new(x, z, 0),
            rotation: Rotation::quarter_turns(turns),
        },
    );
}

/// The truck stop of `truck_stop.rs`, with a bin by the cabinets.
fn build_truck_stop(app: &mut App) {
    place(app, "landing_pad", 40, 40, 0);
    place(app, "fuel_pump", 52, 43, 0);
    place(app, "fuel_tank", 55, 36, 0);
    place(app, "drink_cabinet", 35, 43, 1);
    place(app, "food_cabinet", 35, 46, 1);
    place(app, "bench", 36, 50, 0);
    place(app, "trash_bin", 37, 41, 0);
    assert_eq!(app.world().resource::<ObjectIndex>().len(), 7);
}

fn tick(app: &mut App) {
    app.world_mut().run_schedule(FixedUpdate);
}

/// Hires one of `role` and returns the new staff member.
fn hire(app: &mut App, role: StaffRole) -> Entity {
    command(app, StaffCommand::Hire { role });
    let mut staff = app.world_mut().query::<(Entity, &StaffMember)>();
    staff
        .iter(app.world())
        .max_by_key(|(_, member)| member.id)
        .map(|(entity, _)| entity)
        .expect("hired")
}

fn post(app: &mut App, spec: JobSpec) -> JobId {
    app.world_mut().resource_mut::<JobBoard>().post(spec)
}

fn state(app: &App, id: JobId) -> Option<JobState> {
    app.world().resource::<JobBoard>().state(id)
}

/// Reads finished jobs without taking them from the crates that act on them.
struct Seen(MessageCursor<JobFinished>, Vec<JobFinished>);

impl Seen {
    fn new(app: &App) -> Self {
        Self(
            app.world().resource::<Messages<JobFinished>>().get_cursor(),
            Vec::new(),
        )
    }

    fn update(&mut self, app: &App) {
        let messages = app.world().resource::<Messages<JobFinished>>();
        self.1.extend(self.0.read(messages).copied());
    }
}

#[test]
fn a_boxed_in_technician_builds_the_exit_before_other_work_and_steps_out() {
    use sim::build::Construction;
    use sim::grid::Grid;
    use sim::jobs::Worker;
    use sim::nav::NavGrid;
    use sim::protocol::build::WallId;
    use sim::protocol::coords::WallRun;

    let mut app = server();
    let inside = TilePos::new(30, 30, 0);
    command(
        &mut app,
        StaffCommand::HireAt {
            role: StaffRole::Technician,
            tile: inside,
        },
    );
    let technician = app
        .world_mut()
        .query::<(Entity, &Worker)>()
        .single(app.world())
        .unwrap()
        .0;
    let door = inside.north_edge();
    let outside = inside.offset(0, -1);
    let last_wall = inside.south_edge();
    for edge in inside.edges().into_iter().filter(|edge| *edge != last_wall) {
        app.world_mut().resource_mut::<Grid>().set_wall(edge, WallId(1));
    }
    let section = |edge: sim::protocol::coords::Edge, wall| BuildCommand::PlaceWalls {
        run: WallRun { start: edge.start(), axis: edge.axis, len: 1 },
        wall,
    };
    app.insert_resource(Construction::Staffed);
    command(&mut app, section(last_wall, WallId(1)));
    for _ in 0..200 {
        tick(&mut app);
        if !app.world().resource::<NavGrid>().reaches_outdoors(inside) {
            break;
        }
    }
    assert_eq!(app.world().resource::<Grid>().wall(last_wall), WallId(1));
    assert!(!app.world().resource::<NavGrid>().reachable(inside, outside));

    command(&mut app, section(door, WallId::DOORWAY));
    for _ in 0..sim::construction::tuning::READY_CHECK_TICKS {
        if app
            .world()
            .resource::<JobBoard>()
            .open_job(JobKind::Build, outside)
            .is_some()
        {
            break;
        }
        tick(&mut app);
    }
    assert!(
        app.world()
            .resource::<JobBoard>()
            .open_job(JobKind::Build, outside)
            .is_some()
    );
    let other = post(
        &mut app,
        JobSpec {
            kind: JobKind::Repair,
            tile: inside,
            object: None,
            work: 300,
            priority: 255,
        },
    );
    for _ in 0..500 {
        tick(&mut app);
        assert_eq!(
            state(&app, other),
            Some(JobState::Open),
            "the exit takes precedence"
        );
        if app.world().get::<Worker>(technician).unwrap().tile == outside {
            assert_eq!(app.world().resource::<Grid>().wall(door), WallId::DOORWAY);
            assert!(app.world().resource::<NavGrid>().can_step(inside, outside));
            return;
        }
    }
    panic!("the technician never left through the queued door");
}

#[test]
fn a_janitor_cleans_and_empties_bins_and_a_technician_does_not() {
    let mut app = server();
    build_truck_stop(&mut app);
    let janitor = hire(&mut app, StaffRole::Janitor);
    let technician = hire(&mut app, StaffRole::Technician);
    let mut seen = Seen::new(&app);

    // Three filthy tiles by the cabinets.
    let dirty = [
        TilePos::new(37, 44, 0),
        TilePos::new(38, 46, 0),
        TilePos::new(37, 48, 0),
    ];
    let mut ours = Vec::new();
    for tile in dirty {
        app.world_mut()
            .resource_mut::<Fields>()
            .set(FieldKind::Grime, tile, 220);
        ours.push(post(
            &mut app,
            JobSpec {
                kind: JobKind::CleanTile,
                tile,
                object: None,
                work: 40,
                priority: 250,
            },
        ));
    }
    // A full bin.
    let bin_tile = TilePos::new(37, 41, 0);
    let bin = app
        .world()
        .resource::<ObjectIndex>()
        .top_at(bin_tile)
        .unwrap();
    if let Some(mut fill) = app.world_mut().get_mut::<Bin>(bin) {
        fill.fill = fill.capacity;
    }
    let existing = app
        .world()
        .resource::<JobBoard>()
        .open_job(JobKind::EmptyBin, bin_tile);
    let bin_job = existing.unwrap_or_else(|| {
        post(
            &mut app,
            JobSpec {
                kind: JobKind::EmptyBin,
                tile: bin_tile,
                object: Some(bin),
                work: 30,
                priority: 250,
            },
        )
    });
    ours.push(bin_job);

    let mut technician_worked = false;
    for _ in 0..3000 {
        tick(&mut app);
        seen.update(&app);
        technician_worked |= app
            .world()
            .get::<StaffMember>(technician)
            .is_some_and(|m| m.state == StaffState::Working);
        if ours.iter().all(|&id| state(&app, id) == Some(JobState::Done)) {
            break;
        }
    }
    for &id in &ours {
        assert_eq!(state(&app, id), Some(JobState::Done), "job {id:?}");
        let done = seen.1.iter().find(|f| f.id == id).expect("a finished message");
        assert_eq!(done.worker, Some(janitor), "{:?} done by the janitor", done.spec.kind);
    }
    for finished in &seen.1 {
        if finished.worker == Some(technician) {
            assert_eq!(finished.spec.kind, JobKind::Repair, "technicians only repair");
        }
    }
    assert!(
        !technician_worked
            || seen
                .1
                .iter()
                .any(|f| f.worker == Some(technician) && f.spec.kind == JobKind::Repair),
        "if the technician worked, it was on a repair"
    );
    // The janitor's work had its effect.
    for tile in dirty {
        assert!(app.world().resource::<Fields>().get(FieldKind::Grime, tile) < 220);
    }
    if let Some(fill) = app.world().get::<Bin>(bin) {
        assert!(fill.fill < fill.capacity, "the bin was emptied");
    }
}

#[test]
fn firing_a_janitor_mid_job_reopens_the_job() {
    let mut app = server();
    build_truck_stop(&mut app);
    let janitor = hire(&mut app, StaffRole::Janitor);
    let tile = TilePos::new(38, 52, 0);
    app.world_mut()
        .resource_mut::<Fields>()
        .set(FieldKind::Grime, tile, 250);
    let job = post(
        &mut app,
        JobSpec {
            kind: JobKind::CleanTile,
            tile,
            object: None,
            work: 3000,
            priority: 255,
        },
    );
    let mut working = false;
    for _ in 0..1500 {
        tick(&mut app);
        let board = app.world().resource::<JobBoard>();
        let on_it = board
            .job(job)
            .is_some_and(|j| j.worker == Some(janitor) && j.progress > 5);
        if on_it {
            working = true;
            break;
        }
    }
    assert!(working, "the janitor got to work on it");
    let id = app.world().get::<StaffMember>(janitor).unwrap().id;
    command(&mut app, StaffCommand::Fire { staff: id });
    tick(&mut app);
    tick(&mut app);
    assert_eq!(state(&app, job), Some(JobState::Open));
    assert_eq!(
        app.world().get::<StaffMember>(janitor).unwrap().state,
        StaffState::Leaving
    );
    for _ in 0..2000 {
        tick(&mut app);
        if app.world().get_entity(janitor).is_err() {
            break;
        }
    }
    assert!(app.world().get_entity(janitor).is_err(), "walked off the site");
    assert_eq!(state(&app, job), Some(JobState::Open), "nobody left to do it");
}

#[test]
fn technician_can_remove_a_wall_from_outside_a_sealed_room() {
    use sim::build::Construction;
    use sim::grid::Grid;
    use sim::protocol::build::WallId;
    use sim::protocol::coords::WallRun;

    let mut app = server();
    let inside = TilePos::new(30, 30, 0);
    let outside = inside.offset(0, 1);
    for edge in inside.edges() {
        app.world_mut().resource_mut::<Grid>().set_wall(edge, WallId(1));
    }
    command(
        &mut app,
        StaffCommand::HireAt {
            role: StaffRole::Technician,
            tile: outside,
        },
    );
    app.insert_resource(Construction::Staffed);
    let edge = inside.south_edge();
    command(
        &mut app,
        BuildCommand::RemoveWalls {
            run: WallRun {
                start: edge.start(),
                axis: edge.axis,
                len: 1,
            },
        },
    );
    for _ in 0..200 {
        tick(&mut app);
        if !app.world().resource::<Grid>().has_wall(edge) {
            return;
        }
    }
    panic!("technician could not demolish the wall from outside");
}

#[test]
fn technician_repositions_a_stocked_cabinet_after_reloading_the_move_order() {
    use sim::protocol::economy::{Money, Stock};

    let mut app = server();
    place(&mut app, "food_cabinet", 35, 46, 0);
    let from = TilePos::new(35, 46, 0);
    let to = from.offset(1, 0); // The footprints overlap for one tile.
    let cabinet = app.world().resource::<ObjectIndex>().top_at(from).unwrap();
    let source = app
        .world()
        .resource::<ObjectIndex>()
        .get(cabinet)
        .unwrap()
        .clone();
    let stock = {
        let mut stock = app.world_mut().get_mut::<Stock>(cabinet).unwrap();
        for slot in &mut stock.slots {
            slot.auto_restock = false;
        }
        stock.slots[0].units = 7;
        stock.slots[0].incoming = 1;
        stock.slots[0].due = Some(10_000);
        stock.slots[0].price = Money::credits(19);
        stock.clone()
    };
    app.world_mut().get_mut::<sim::wear::Upkeep>(cabinet).unwrap().wear = 24.0;
    let rotation = Rotation::quarter_turns(1);
    command(
        &mut app,
        BuildCommand::MoveObject {
            source,
            origin: to,
            rotation,
        },
    );
    for _ in 0..120 {
        tick(&mut app);
    }
    assert_eq!(
        app.world().resource::<ObjectIndex>().top_at(from),
        Some(cabinet)
    );
    assert_eq!(app.world().resource::<sim::build::Blueprints>().len(), 1);

    let info = sim::save::save_info(app.world_mut(), None);
    let bytes = sim::save::capture(app.world_mut(), info).encode().unwrap();
    let mut app = server();
    sim::save::restore(
        app.world_mut(),
        &sim::save::format::read_file(&bytes).unwrap(),
    )
    .unwrap();
    let cabinet = app.world().resource::<ObjectIndex>().top_at(from).unwrap();
    command(
        &mut app,
        StaffCommand::HireAt {
            role: StaffRole::Technician,
            tile: from.offset(3, 1),
        },
    );
    for _ in 0..1000 {
        tick(&mut app);
        if app.world().resource::<sim::build::Blueprints>().is_empty() {
            break;
        }
    }
    let index = app.world().resource::<ObjectIndex>();
    assert_eq!(index.top_at(from), None);
    assert_eq!(index.top_at(to), Some(cabinet));
    assert_eq!(index.get(cabinet).unwrap().rotation, rotation);
    assert_eq!(app.world().get::<Stock>(cabinet), Some(&stock));
    assert!(app.world().get::<sim::wear::Upkeep>(cabinet).unwrap().wear >= 24.0);
}
