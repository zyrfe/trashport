//! End to end, headless: the truck stop of `mess_grime.rs`. Left with
//! nobody to clean for days (four: the wind slows it down on the open pad),
//! the landing pad's scorch marks set into crust, which mopping cannot
//! shift; a janitor hired then scrubs it off with deep cleans. With a
//! janitor from the start, nothing ever encrusts.

use bevy::ecs::message::Messages;
use bevy::prelude::*;
use bevy_replicon::prelude::*;
use sim::SimPlugins;
use sim::build::ObjectIndex;
use sim::fields::Fields;
use sim::grime::{CleaningJobs, tuning};
use sim::protocol::build::{BuildCommand, FloorId};
use sim::protocol::clock::TICKS_PER_DAY;
use sim::protocol::coords::{Rotation, TilePos, TileRect};
use sim::protocol::economy::{Money, Wallet};
use sim::protocol::fields::FieldKind;
use sim::protocol::grime::{ENCRUSTED, ENCRUSTED_GRIME, is_encrusted};
use sim::protocol::jobs::{JobFinished, JobKind, StaffRole};
use sim::protocol::peons::StaffCommand;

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

/// The truck stop of `mess_grime.rs`, with a staff locker by the apron.
fn build_truck_stop(app: &mut App) {
    command(
        app,
        BuildCommand::PlaceFloor {
            rect: TileRect::from_corners(TilePos::new(32, 38, 0), TilePos::new(39, 53, 0)),
            floor: FloorId(1),
        },
    );
    place(app, "landing_pad", 40, 40, 0);
    place(app, "fuel_pump", 52, 43, 0);
    place(app, "fuel_tank", 55, 36, 0);
    place(app, "drink_cabinet", 35, 43, 1);
    place(app, "food_cabinet", 35, 46, 1);
    place(app, "bench", 36, 50, 0);
    place(app, "trash_bin", 34, 45, 0);
    place(app, "staff_locker", 33, 39, 0);
    app.update();
    assert!(app.world().resource::<ObjectIndex>().len() >= 7);
}

fn hire_janitor(app: &mut App) {
    app.world_mut().resource_mut::<Wallet>().balance += Money::credits(2_000);
    command(
        app,
        StaffCommand::Hire {
            role: StaffRole::Janitor,
        },
    );
    app.update();
}

fn days(app: &mut App, days: u64) {
    for _ in 0..days * TICKS_PER_DAY {
        app.world_mut().run_schedule(FixedUpdate);
    }
}

/// Encrusted tiles now, and the most crust on any tile.
fn crust(app: &App) -> (usize, u8) {
    let fields = app.world().resource::<Fields>();
    let encrusted = fields
        .nonzero(FieldKind::Crust)
        .filter(|&(_, crust)| is_encrusted(crust))
        .count();
    let most = fields
        .nonzero(FieldKind::Crust)
        .map(|(_, crust)| crust)
        .max()
        .unwrap_or(0);
    (encrusted, most)
}

/// Deep cleans finished by a worker since the start, from the finished
/// jobs the board has sent (fixed ticks alone never clear messages).
fn deep_cleans_by_staff(app: &App) -> usize {
    let messages = app.world().resource::<Messages<JobFinished>>();
    let mut cursor = messages.get_cursor();
    cursor
        .read(messages)
        .filter(|done| {
            done.spec.kind == JobKind::CleanTile
                && done.spec.work >= tuning::DEEP_CLEAN_WORK
                && done.worker.is_some()
        })
        .count()
}

#[test]
fn neglect_encrusts_the_pad_and_a_janitor_scrubs_it_off() {
    let mut app = server();
    build_truck_stop(&mut app);
    days(&mut app, 4);
    let (neglected, most) = crust(&app);
    let deep_posted = {
        let jobs = app.world().resource::<CleaningJobs>();
        jobs.tiles.values().filter(|id| jobs.is_deep(**id)).count()
    };
    eprintln!(
        "four days alone: {neglected} tiles encrusted (most crust {most} hours), \
         {deep_posted} deep cleans posted"
    );
    assert!(neglected >= 4, "the pad is scorched into the concrete");
    assert!(deep_posted >= 1, "deep cleans wait for someone");
    // Mopping alone cannot help: every encrusted tile still reads grimy.
    {
        let fields = app.world().resource::<Fields>();
        for (tile, crust) in fields.nonzero(FieldKind::Crust) {
            if is_encrusted(crust) {
                assert!(
                    fields.get(FieldKind::Grime, tile) >= ENCRUSTED_GRIME,
                    "{tile:?}"
                );
            }
        }
    }

    hire_janitor(&mut app);
    days(&mut app, 2);
    let (left, _) = crust(&app);
    let scrubbed = deep_cleans_by_staff(&app);
    eprintln!("two days with a janitor: {left} encrusted left, {scrubbed} deep cleans done");
    // Each deep clean scrubs a patch of nine, but there is a lot of other
    // mess after three days, so one janitor works through it over days.
    assert!(scrubbed >= 3, "the janitor deep cleaned: {scrubbed}");
    assert!(left * 4 < neglected * 3, "{left} of {neglected} left");
}

#[test]
fn a_janitor_from_the_start_keeps_crust_away() {
    let mut app = server();
    build_truck_stop(&mut app);
    hire_janitor(&mut app);
    days(&mut app, 3);
    let (encrusted, most) = crust(&app);
    eprintln!("three days with a janitor: {encrusted} encrusted, most crust {most} hours");
    assert_eq!(encrusted, 0);
    assert!(most < ENCRUSTED / 2, "crust never got going: {most} hours");
}
