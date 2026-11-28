//! Saves in slots, end to end: every section comes back exactly as it was
//! saved; a host started from a slot is a normal host that clients join
//! over UDP and see the port of; saving on command works from the host and
//! is refused from anyone else; and a slot made by a new game can be
//! loaded straight away.
//!
//! Every slot lives in a temporary folder.

mod support;

use std::net::{Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use sim::SimPlugins;
use sim::build::ObjectIndex;
use sim::net::{ListenAddr, LocalPlayer, NetMode, NetPlugin};
use sim::protocol::clock::{GameClock, TICKS_PER_DAY};
use sim::protocol::feedback::CommandRejected;
use sim::protocol::save::{SaveCommand, SaveFinished, SaveStatus};
use sim::protocol::site::Site;
use sim::save::slots::{self, NewSlot, SlotState, TempDir};
use sim::save::{ActiveSlot, PendingLoad, SaveKind, format};
use support::*;

/// Every section, saved from a busy port, restored into a fresh world and
/// saved again at once, reads the same.
#[test]
fn every_section_round_trips() {
    let mut app = server();
    grand_promenade(&mut app);
    hire(&mut app, sim::protocol::jobs::StaffRole::Technician);
    // Research under way and a nest growing, so every section has work.
    place(&mut app, "research_bench", 30, 46, 0);
    command(
        &mut app,
        sim::protocol::research::ResearchCommand::SetFunding(
            sim::protocol::research::Funding::Normal,
        ),
    );
    let data = app
        .world()
        .resource::<sim::protocol::defs::GameData>()
        .clone();
    if let Some(project) = data
        .research
        .projects
        .iter()
        .find(|p| p.requires.is_empty())
    {
        command(
            &mut app,
            sim::protocol::research::ResearchCommand::SetActive(Some(project.id.clone())),
        );
    }
    let (nest, colony) = sim::pests::new_nest(
        &data.pests[0],
        sim::protocol::coords::TilePos::new(26, 44, 0),
        6.0,
        0,
    );
    app.world_mut()
        .spawn((nest, colony, bevy_replicon::prelude::Replicated));
    for _ in 0..TICKS_PER_DAY + 500 {
        step(&mut app);
    }
    let bytes = sim::save::save_bytes(app.world_mut()).unwrap();
    let file = format::read_file(&bytes).unwrap();

    // A fresh world after its Startup, restored by hand so nothing runs in
    // between.
    let mut fresh = server();
    sim::save::restore(fresh.world_mut(), &file).expect("restored");
    let again = format::read_file(&sim::save::save_bytes(fresh.world_mut()).unwrap()).unwrap();
    assert_eq!(
        file.header.entities, again.header.entities,
        "the same entities"
    );
    let mut differ = Vec::new();
    for section in &file.sections {
        let other = again.section(&section.name).expect("the section again");
        if other.data != section.data {
            let a = format::dump(&section.data).unwrap();
            let b = format::dump(&other.data).unwrap();
            let line = a
                .lines()
                .zip(b.lines())
                .position(|(x, y)| x != y)
                .unwrap_or(0);
            eprintln!(
                "section `{}` differs from line {line}:\n  {}\n  {}",
                section.name,
                a.lines().nth(line).unwrap_or(""),
                b.lines().nth(line).unwrap_or("")
            );
            differ.push(section.name.clone());
        }
        eprintln!("  {:<10} {:>8} bytes", section.name, section.data.len());
    }
    assert!(
        differ.is_empty(),
        "sections that do not round-trip: {differ:?}"
    );
}

fn host(configure: impl FnOnce(&mut App)) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        SimPlugins.set(NetPlugin {
            mode: NetMode::Host { port: 0 },
        }),
    ));
    configure(&mut app);
    app.finish();
    app.cleanup();
    app.update();
    app
}

fn client(server: &App) -> App {
    let port = server.world().resource::<ListenAddr>().0.port();
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        SimPlugins.set(NetPlugin {
            mode: NetMode::Join {
                addr: SocketAddr::new(Ipv4Addr::LOCALHOST.into(), port),
            },
        }),
    ));
    app.finish();
    app.cleanup();
    app
}

fn run_until(apps: &mut [&mut App], what: &str, mut done: impl FnMut(&mut [&mut App]) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        for app in apps.iter_mut() {
            app.update();
        }
        if done(apps) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn objects(app: &App) -> usize {
    app.world().resource::<ObjectIndex>().len()
}

/// A truck stop saved into a slot, loaded by a host: two clients join, see
/// the same port, and only the host may save it.
#[test]
fn a_host_loads_a_slot_and_clients_join_it() {
    let temp = TempDir::new("host");
    let root = temp.root();
    let mut made = server();
    truck_stop(&mut made);
    for _ in 0..600 {
        step(&mut made);
    }
    let entry = slots::create_slot(
        &root,
        &NewSlot {
            name: "Truck stop".into(),
            ..Default::default()
        },
    )
    .unwrap();
    made.world_mut().insert_resource(ActiveSlot {
        root: root.clone(),
        id: entry.id.clone(),
        name: entry.meta.name.clone(),
        autosave_secs: 0,
        save_at_start: false,
    });
    sim::save::save_blocking(made.world_mut(), sim::protocol::save::SaveReason::Manual)
        .unwrap()
        .unwrap();
    let made_objects = objects(&made);
    let made_tick = made.world().resource::<GameClock>().tick;

    let pending = PendingLoad::read(&entry.dir.join(SaveKind::Current.file_name())).unwrap();
    let slot = ActiveSlot {
        save_at_start: false,
        ..made.world().resource::<ActiveSlot>().clone()
    };
    let mut server = host(|app| {
        app.insert_resource(pending);
        app.insert_resource(slot);
    });
    assert_eq!(objects(&server), made_objects);
    assert_eq!(server.world().resource::<GameClock>().tick, made_tick);

    let mut first = client(&server);
    run_until(&mut [&mut server, &mut first], "the host to join", |apps| {
        let c = &apps[1];
        c.world().resource::<LocalPlayer>().entity.is_some()
            && c.world().get_resource::<Site>().is_some()
            && objects(c) == made_objects
    });
    let mut second = client(&server);
    run_until(
        &mut [&mut server, &mut first, &mut second],
        "a second player to join and see the port",
        |apps| {
            let c = &apps[2];
            c.world().resource::<LocalPlayer>().entity.is_some() && objects(c) == made_objects
        },
    );
    assert_eq!(
        second
            .world()
            .get_resource::<SaveStatus>()
            .and_then(|s| s.slot.clone()),
        Some("Truck stop".to_owned()),
        "clients see the slot"
    );

    // The second player is not the host: refused.
    second.world_mut().write_message(SaveCommand::SaveNow);
    run_until(
        &mut [&mut server, &mut first, &mut second],
        "the refusal",
        |apps| {
            apps[2]
                .world_mut()
                .resource_mut::<Messages<CommandRejected>>()
                .drain()
                .any(|r| r.reason.contains("Only the host"))
        },
    );
    // The host saves.
    let before = slots::find_slot(&root, &entry.id).unwrap().meta.saved_at;
    first.world_mut().write_message(SaveCommand::SaveNow);
    run_until(
        &mut [&mut server, &mut first, &mut second],
        "the save to finish",
        |apps| {
            apps[1]
                .world_mut()
                .resource_mut::<Messages<SaveFinished>>()
                .drain()
                .any(|m| m.result.is_ok())
        },
    );
    let after = slots::find_slot(&root, &entry.id).unwrap();
    assert_eq!(after.state, SlotState::Ready);
    assert!(after.meta.saved_at >= before);
    assert!(entry.dir.join(SaveKind::Manual.file_name()).is_file());
}

/// A new game in a new slot saves itself in its first frame, so the slot
/// can be loaded at once; a day later it has saved again at the new day.
#[test]
fn a_new_game_saves_into_its_slot() {
    let temp = TempDir::new("new");
    let root = temp.root();
    let entry = slots::create_slot(
        &root,
        &NewSlot {
            name: "Fresh".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let mut app = server_with(|app| {
        app.insert_resource(sim::scenario::StartingScenario::inherited_station());
        app.insert_resource(ActiveSlot {
            root: root.clone(),
            id: entry.id.clone(),
            name: "Fresh".into(),
            autosave_secs: 0,
            save_at_start: true,
        });
    });
    app.update();
    sim::save::wait_for_saves(app.world_mut());
    let slot = slots::find_slot(&root, &entry.id).unwrap();
    assert_eq!(slot.state, SlotState::Ready, "{slot:?}");
    assert_eq!(slot.meta.day, 1);
    assert!(slot.meta.summary.contains("Day 1"), "{}", slot.meta.summary);

    while app.world().resource::<GameClock>().day() < 2 {
        step(&mut app);
    }
    step(&mut app);
    sim::save::wait_for_saves(app.world_mut());
    let slot = slots::find_slot(&root, &entry.id).unwrap();
    assert_eq!(slot.meta.day, 2, "saved at the new day");
    assert!(entry.dir.join(SaveKind::Auto(2).file_name()).is_file());
    let file = slots::read_save(&entry.dir.join(SaveKind::Current.file_name())).unwrap();
    let loaded = server_with(|app| {
        app.insert_resource(PendingLoad::new(file, "slot"));
    });
    assert!(loaded.world().contains_resource::<sim::save::Loaded>());
}
