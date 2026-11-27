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
