//! Saving and loading: a game saved, loaded into a fresh server and played
//! on is the same game as one never stopped, tick for tick.
//!
//! The standard promenade is run to the middle of a shift (ships docked,
//! crew and passengers ashore, meals on order, jobs claimed, a delivery on
//! its way, a nest growing, research under way) and saved. The original
//! plays on; a fresh server loads the save and plays the same ticks. The
//! wallet, the ledger, the traffic, every room's books, every stock, every
//! peon, every ship, reputation, cleanliness, the jobs, research, the
//! guide, the nests and the reports must be identical, and a digest every
//! few ticks pins down the first tick that differs if they are not.
//!
//! ```text
//! cargo test -p sim --test save_load -- --nocapture
//! cargo test -p sim --release --test save_load -- --ignored --nocapture
//! ```

mod support;

use bevy::prelude::*;
use sim::protocol::build::PlacedObject;
use sim::protocol::clock::{GameClock, TICKS_PER_DAY};
use sim::protocol::coords::TilePos;
use sim::protocol::economy::Stock;
use sim::protocol::jobs::{JobSummary, StaffRole};
use sim::protocol::peons::{Peon, PeonRole};
use sim::protocol::research::{Funding, ResearchCommand, ResearchState};
use sim::protocol::ships::{Ship, ShipPhase};
use sim::save::{PendingLoad, format};
use support::*;

/// The promenade with a technician, and a research bench funded with every
/// project it can start queued.
fn busy_promenade(app: &mut App) {
    promenade(app);
    hire(app, StaffRole::Technician);
    place(app, "research_bench", 30, 46, 0);
    command(app, ResearchCommand::SetFunding(Funding::Normal));
    let projects: Vec<String> = app
        .world()
        .resource::<sim::protocol::defs::GameData>()
        .research
        .projects
        .iter()
        .filter(|p| p.requires.is_empty())
        .map(|p| p.id.clone())
        .collect();
    for project in projects {
        command(app, ResearchCommand::Enqueue(project));
    }
}

/// A nest of the first pest, as if it had just moved in.
fn add_nest(app: &mut App, tile: TilePos) {
    let data = app
        .world()
        .resource::<sim::protocol::defs::GameData>()
        .clone();
    let def = data.pests.first().expect("a pest").clone();
    let now = app.world().resource::<GameClock>().tick;
    let (nest, colony) = sim::pests::new_nest(&def, tile, 6.0, now);
    app.world_mut()
        .spawn((nest, colony, bevy_replicon::prelude::Replicated));
}

/// Plays the busy promenade on past `from` until the port is as busy as a
/// save should be tested on: ships docked, crew and passengers ashore,
/// meals on order, jobs claimed, a delivery on its way, research under way
/// and a nest growing.
fn run_to_busy(app: &mut App, from: u64) {
    while app.world().resource::<GameClock>().tick < from {
        step(app);
    }
    let ignore = ["a nest", "a delivery on its way"];
    for _ in 0..TICKS_PER_DAY * 2 {
        let ready = match busy(app) {
            Ok(()) => true,
            Err(lacking) => lacking.split(", ").all(|what| ignore.contains(&what)),
        };
        if ready {
            add_nest(app, TilePos::new(26, 44, 0));
            order_stock(app);
            step(app);
            match busy(app) {
                Ok(()) => return,
                Err(lacking) => panic!("busy but for: {lacking}"),
            }
        }
        step(app);
    }
    panic!("never busy: {:?}", busy(app));
}

/// Orders stock for the first slot anywhere with room for it.
fn order_stock(app: &mut App) {
    let world = app.world_mut();
    let mut slots: Vec<(TilePos, usize)> = world
        .query::<(&PlacedObject, &Stock)>()
        .iter(world)
        .flat_map(|(object, stock)| {
            stock
                .slots
                .iter()
                .enumerate()
                .filter(|(_, slot)| slot.shortfall() > 0 && slot.incoming == 0)
                .map(|(i, _)| (object.origin, i))
                .collect::<Vec<_>>()
        })
        .collect();
    slots.sort();
    if let Some((object, slot)) = slots.first().copied() {
        command(
            app,
            sim::protocol::economy::EconomyCommand::RestockNow {
                object,
                slot,
                units: None,
            },
        );
    }
}

/// What a busy port lacks, if anything.
fn busy(app: &mut App) -> Result<(), String> {
    let world = app.world_mut();
    let docked = world
        .query::<&Ship>()
        .iter(world)
        .filter(|s| s.phase == ShipPhase::Docked)
        .count();
    let (crew, passengers) = world
        .query::<&Peon>()
        .iter(world)
        .fold((0, 0), |(c, p), peon| match peon.role {
            PeonRole::Crew { .. } => (c + 1, p),
            PeonRole::Passenger { .. } => (c, p + 1),
            PeonRole::Staff { .. } => (c, p),
        });
    let orders: usize = world
        .resource::<sim::peons::life::RoomLife>()
        .kitchens
        .values()
        .map(|q| q.len())
        .sum();
    let claimed = world.resource::<JobSummary>().claimed();
    let deliveries = world
        .query::<&Stock>()
        .iter(world)
        .flat_map(|s| s.slots.iter())
        .filter(|slot| slot.incoming > 0)
        .count();
    let nests = world
        .query::<&sim::protocol::pests::Nest>()
        .iter(world)
        .count();
    let research = world.resource::<ResearchState>().active.is_some();
    let lacking: Vec<&str> = [
        ("a docked ship", docked > 0),
        ("crew ashore", crew > 0),
        ("passengers ashore", passengers > 0),
        ("a meal on order", orders > 0),
        ("a claimed job", claimed > 0),
        ("a delivery on its way", deliveries > 0),
        ("a nest", nests > 0),
        ("research", research),
    ]
    .into_iter()
    .filter(|(_, have)| !have)
    .map(|(what, _)| what)
    .collect();
    if lacking.is_empty() {
        Ok(())
    } else {
        Err(lacking.join(", "))
    }
}

/// What is going on at the moment of saving, to be sure the save covers
/// a busy port.
fn describe(app: &mut App) -> String {
    let world = app.world_mut();
    let docked = world
        .query::<&Ship>()
        .iter(world)
        .filter(|s| s.phase == ShipPhase::Docked)
        .count();
    let (crew, passengers) = world
        .query::<&Peon>()
        .iter(world)
        .fold((0, 0), |(c, p), peon| match peon.role {
            PeonRole::Crew { .. } => (c + 1, p),
            PeonRole::Passenger { .. } => (c, p + 1),
            PeonRole::Staff { .. } => (c, p),
        });
    let orders: usize = world
        .resource::<sim::peons::life::RoomLife>()
        .kitchens
        .values()
        .map(|q| q.len())
        .sum();
    let claimed = world.resource::<JobSummary>().claimed();
    let deliveries = world
        .query::<&Stock>()
        .iter(world)
        .flat_map(|s| s.slots.iter())
        .filter(|slot| slot.incoming > 0)
        .count();
    let nests = world
        .query::<&sim::protocol::pests::Nest>()
        .iter(world)
        .count();
    let research = world.resource::<ResearchState>().active.clone();
    let objects = world.query::<&PlacedObject>().iter(world).count();
    format!(
        "{docked} ships docked, {crew} crew and {passengers} passengers ashore, {orders} meals \
         on order, {claimed} jobs claimed, {deliveries} deliveries on their way, {nests} nests, \
         research {research:?}, {objects} objects"
    )
}

/// Plays `ticks` ticks, a frame after each, with a digest every few.
fn play_on(app: &mut App, ticks: u64) -> (Vec<(u64, u64)>, Snapshot) {
    let mut digests = Vec::new();
    for _ in 0..ticks {
        step(app);
        let tick = app.world().resource::<GameClock>().tick;
        if tick.is_multiple_of(5) {
            digests.push((tick, digest(app)));
        }
    }
    (digests, snapshot(app))
}

/// A fresh server with `bytes` loaded, its first frame run.
fn load(bytes: &[u8]) -> App {
    let file = format::read_file(bytes).expect("the save reads");
    let app = server_with(|app| {
        app.insert_resource(PendingLoad::new(file, "a test save"));
    });
    assert!(
        app.world()
            .get_resource::<sim::save::LoadFailed>()
            .is_none(),
        "{:?}",
        app.world().get_resource::<sim::save::LoadFailed>()
    );
    app
}

fn compare(what: &str, a: &(Vec<(u64, u64)>, Snapshot), b: &(Vec<(u64, u64)>, Snapshot)) {
    let first = a.0.iter().zip(&b.0).find(|(x, y)| x != y).map(|(x, _)| x.0);
    let (x, y) = (&a.1, &b.1);
    let parts = [
        ("tick", x.tick == y.tick),
        ("wallet", x.wallet == y.wallet),
        ("ledger", x.ledger == y.ledger),
        ("traffic", x.traffic == y.traffic),
        ("room books", x.rooms == y.rooms),
        ("stocks", x.stocks == y.stocks),
        ("peons", x.peons == y.peons),
        ("ships", x.ships == y.ships),
        ("reputation", x.reputation == y.reputation),
        ("cleanliness", x.cleanliness == y.cleanliness),
        ("jobs", x.jobs == y.jobs),
        ("research", x.research == y.research),
        ("guide", x.guide == y.guide),
        ("nests", x.nests == y.nests),
        ("wear", x.wear == y.wear),
        ("pests", x.pests == y.pests),
        ("profile", x.profile == y.profile),
    ];
    let differ: Vec<&str> = parts
        .iter()
        .filter(|(_, same)| !same)
        .map(|(n, _)| *n)
        .collect();
    if differ.is_empty() && first.is_none() {
        return;
    }
    for (p, q) in x.peons.iter().zip(&y.peons) {
        if p != q {
            eprintln!("first peon to differ:\n  {p:?}\n  {q:?}");
            break;
        }
    }
    if x.peons.len() != y.peons.len() {
        eprintln!("{} peons against {}", x.peons.len(), y.peons.len());
    }
    if x.wallet != y.wallet {
        eprintln!("wallets: {} against {}", x.wallet, y.wallet);
    }
    if x.ledger != y.ledger {
        eprintln!(
            "ledger today:\n  {:?}\n  {:?}",
            x.ledger.today, y.ledger.today
        );
    }
    panic!("{what}: first digest to differ at tick {first:?}; these differ: {differ:?}");
}

/// Save at `at`, then play `then` ticks both ways.
fn save_load_continue(build: fn(&mut App), at: u64, then: u64) {
    let started = std::time::Instant::now();
    let mut original = server();
    build(&mut original);
    run_to_busy(&mut original, at);
    let at = original.world().resource::<GameClock>().tick;
    let busy = describe(&mut original);
    let captured = std::time::Instant::now();
    let bytes = sim::save::save_bytes(original.world_mut()).expect("saved");
    let save_time = captured.elapsed();
    let kept = play_on(&mut original, then);

    let load_started = std::time::Instant::now();
    let mut loaded = load(&bytes);
    let load_time = load_started.elapsed();
    let resumed = play_on(&mut loaded, then);
    eprintln!(
        "saved at tick {at} ({busy}): {} KB, saved in {:.0} ms, loaded in {:.0} ms; {then} ticks \
         on both ways; {:.1} s in all",
        bytes.len() / 1024,
        save_time.as_secs_f64() * 1000.0,
        load_time.as_secs_f64() * 1000.0,
        started.elapsed().as_secs_f64()
    );
    compare("saved, loaded and played on", &kept, &resumed);
}

/// Mid-shift on day 2 of the busy promenade, then three game hours on.
#[test]
fn a_loaded_promenade_plays_on_as_the_original() {
    save_load_continue(busy_promenade, TICKS_PER_DAY + TICKS_PER_DAY / 3, 450);
}

/// Several game days, saving and loading again and again, each time
/// against a run never stopped. Release only: about a minute.
#[test]
#[ignore]
fn saving_and_loading_every_half_day_changes_nothing() {
    let days = days_or(4);
    let mut original = server();
    busy_promenade(&mut original);
    let mut hopping = server();
    busy_promenade(&mut hopping);
    let half = TICKS_PER_DAY / 2;
    for round in 0..days * 2 {
        let kept = play_on(&mut original, half);
        let resumed = play_on(&mut hopping, half);
        compare(&format!("round {round}"), &kept, &resumed);
        let bytes = sim::save::save_bytes(hopping.world_mut()).expect("saved");
        hopping = load(&bytes);
        eprintln!(
            "round {round}: {} KB at tick {}",
            bytes.len() / 1024,
            kept.1.tick
        );
    }
}

/// Loading a save does not apply the starting scenario again, and the
/// guide's progress comes back as it was.
#[test]
fn a_loaded_game_keeps_its_scenario_and_guide() {
    let mut app = server_with(|app| {
        app.insert_resource(sim::scenario::StartingScenario::inherited_station());
    });
    for _ in 0..600 {
        step(&mut app);
    }
    let objects = |app: &mut App| {
        let world = app.world_mut();
        world.query::<&PlacedObject>().iter(world).count()
    };
    // Some progress to keep: the first open step skipped.
    let open = app
        .world()
        .resource::<sim::protocol::guide::GuideState>()
        .active()
        .next()
        .map(|step| step.id.clone())
        .expect("an open step");
    command(
        &mut app,
        sim::protocol::guide::GuideCommand::SkipStep(open.clone()),
    );
    step(&mut app);
    let before = objects(&mut app);
    let guide = app
        .world()
        .get_resource::<sim::protocol::guide::GuideState>()
        .cloned()
        .expect("a guide");
    let wallet = app
        .world()
        .resource::<sim::protocol::economy::Wallet>()
        .balance;
    let bytes = sim::save::save_bytes(app.world_mut()).expect("saved");
    // The server loading it has been told to start the scenario, as a game
    // binary might: it must not.
    let file = format::read_file(&bytes).unwrap();
    let mut loaded = server_with(|app| {
        app.insert_resource(sim::scenario::StartingScenario::inherited_station());
        app.insert_resource(PendingLoad::new(file, "test"));
    });
    assert_eq!(
        objects(&mut loaded),
        before,
        "the station is not built twice"
    );
    assert_eq!(
        loaded
            .world()
            .get_resource::<sim::protocol::guide::GuideState>(),
        Some(&guide),
        "the guide is as it was"
    );
    assert_eq!(
        loaded
            .world()
            .resource::<sim::protocol::economy::Wallet>()
            .balance,
        wallet,
        "no reward or set-up money paid again"
    );
    let done = guide
        .steps
        .iter()
        .filter(|s| s.state == sim::protocol::guide::StepState::Done)
        .count();
    assert_ne!(
        guide.step(&open).map(|s| s.state),
        Some(sim::protocol::guide::StepState::Active),
        "the skipped step stays skipped"
    );
    // And it goes on the same: the guide is not opened again.
    for _ in 0..300 {
        step(&mut app);
        step(&mut loaded);
    }
    assert_eq!(
        app.world()
            .get_resource::<sim::protocol::guide::GuideState>(),
        loaded
            .world()
            .get_resource::<sim::protocol::guide::GuideState>()
    );
    assert_eq!(
        app.world()
            .resource::<sim::protocol::economy::Wallet>()
            .balance,
        loaded
            .world()
            .resource::<sim::protocol::economy::Wallet>()
            .balance
    );
    eprintln!("{before} objects, {done} guide steps done, `{open}` skipped, wallet {wallet}");
}

/// A 512 by 512 site floored edge to edge, with 300 rooms, objects in
/// each and grime everywhere: how long a save holds up the tick, how long
/// it takes in all, and how big the file is. Release only.
#[test]
#[ignore]
fn a_big_port_saves_quickly() {
    use sim::protocol::build::{BuildCommand, FloorId};
    use sim::protocol::defs::MapDef;
    use sim::protocol::economy::{Money, Wallet};
    use sim::protocol::fields::FieldKind;

    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        sim::SimPlugins.set(sim::grid::GridPlugin {
            map: Some("huge".into()),
        }),
    ));
    app.world_mut()
        .resource_mut::<sim::protocol::defs::GameData>()
        .maps
        .push(MapDef {
            id: "huge".into(),
            name: "Huge".into(),
            size: (512, 512),
            levels: 1,
            start_focus: (256.0, 256.0),
        });
    app.finish();
    app.cleanup();
    app.update();
    app.world_mut().resource_mut::<Wallet>().balance = Money::credits(100_000_000);
    for x in (0..512).step_by(64) {
        for z in (0..512).step_by(64) {
            command(
                &mut app,
                BuildCommand::PlaceFloor {
                    rect: rect(x, z, x + 63, z + 63),
                    floor: FloorId(1),
                },
            );
        }
    }
    let mut rooms = 0;
    'rows: for row in 0..20 {
        for col in 0..15 {
            let (x, z) = (10 + col * 33, 10 + row * 25);
            designate(&mut app, "lounge", rect(x, z, x + 5, z + 5));
            try_place(&mut app, "bench", x, z, 0);
            try_place(&mut app, "planter", x + 3, z + 3, 0);
            rooms += 1;
            if rooms == 300 {
                break 'rows;
            }
        }
    }
    {
        let mut fields = app.world_mut().resource_mut::<sim::fields::Fields>();
        for x in 0..512 {
            for z in 0..512 {
                let tile = TilePos::new(x, z, 0);
                fields.set(FieldKind::Grime, tile, ((x * 7 + z * 3) % 200) as u8);
                if (x + z) % 9 == 0 {
                    fields.set(FieldKind::Litter, tile, 1);
                }
            }
        }
    }
    for _ in 0..20 {
        step(&mut app);
    }
    let room_count = app.world().resource::<sim::rooms::Rooms>().len();
    let started = std::time::Instant::now();
    let info = sim::save::save_info(app.world_mut(), None);
    let snapshot = sim::save::capture(app.world_mut(), info);
    let capture = started.elapsed();
    let bytes = snapshot.encode().expect("saved");
    let total = started.elapsed();
    let file = format::read_file(&bytes).unwrap();
    let raw: usize = file.sections.iter().map(|s| s.data.len()).sum();
    let sizes: Vec<String> = file
        .sections
        .iter()
        .map(|s| format!("{} {} KB", s.name, s.data.len() / 1024))
        .collect();
    let load_started = std::time::Instant::now();
    let loaded = load(&bytes);
    let load_time = load_started.elapsed();
    eprintln!(
        "512 x 512, {room_count} rooms: capture {:.1} ms, capture to bytes {:.0} ms, {} KB \
         ({} KB before compression: {}); load and first frame {:.0} ms",
        capture.as_secs_f64() * 1000.0,
        total.as_secs_f64() * 1000.0,
        bytes.len() / 1024,
        raw / 1024,
        sizes.join(", "),
        load_time.as_secs_f64() * 1000.0
    );
    assert_eq!(
        loaded.world().resource::<sim::rooms::Rooms>().len(),
        room_count
    );
    assert!(capture.as_millis() < 200, "capture took {capture:?}");
}

/// Debugging aid: the original and the loaded game side by side, tick by
/// tick, printing the first peon whose mind or walk differs.
#[test]
#[ignore]
fn lockstep() {
    let mut original = server();
    busy_promenade(&mut original);
    let at = std::env::var("AT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(TICKS_PER_DAY + TICKS_PER_DAY / 3);
    if std::env::var("AT").is_ok() {
        while original.world().resource::<GameClock>().tick < at {
            step(&mut original);
        }
    } else {
        run_to_busy(&mut original, at);
    }
    let bytes = sim::save::save_bytes(original.world_mut()).expect("saved");
    if std::env::var("DUMP").is_ok() {
        let file = format::read_file(&bytes).unwrap();
        for name in std::env::var("DUMP").unwrap().split(',') {
            if let Some(section) = file.section(name) {
                eprintln!("--- {name}\n{}", format::dump(&section.data).unwrap());
            }
        }
    }
    let mut loaded = load(&bytes);
    if std::env::var("DUMP").is_ok() {
        let again = sim::save::save_bytes(loaded.world_mut()).unwrap();
        let file = format::read_file(&again).unwrap();
        for name in std::env::var("DUMP").unwrap().split(',') {
            if let Some(section) = file.section(name) {
                eprintln!(
                    "--- loaded {name}\n{}",
                    format::dump(&section.data).unwrap()
                );
            }
        }
    }
    fn no_entities(text: String) -> String {
        let mut out = String::new();
        let chars: Vec<char> = text.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            if i > start
                && i < chars.len()
                && chars[i] == 'v'
                && i + 1 < chars.len()
                && chars[i + 1].is_ascii_digit()
            {
                i += 1;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
                out.push('E');
            } else if i > start {
                out.extend(&chars[start..i]);
            } else {
                out.push(chars[i]);
                i += 1;
            }
        }
        out
    }
    let minds = |app: &mut App| {
        let world = app.world_mut();
        let mut v: Vec<(u64, String)> = world
            .query::<(
                &sim::peons::Brain,
                &sim::protocol::peons::PeonMotion,
                Option<&sim::peons::Walker>,
                Option<&sim::peons::staff::Staff>,
            )>()
            .iter(world)
            .map(|(b, m, w, s)| {
                (
                    b.serial,
                    no_entities(format!("{:?}\n{:?}\n{:?}\n{:?}", b, m, w, s)),
                )
            })
            .collect();
        v.sort_by_key(|(s, _)| *s);
        let board = world.resource::<sim::jobs::JobBoard>();
        let mut jobs: Vec<String> = board
            .jobs()
            .map(|(id, job)| {
                format!(
                    "{id:?} {:?} {:?} {:?} parked {} {}",
                    job.spec.kind, job.spec.tile, job.state, job.parked, job.progress
                )
            })
            .collect();
        jobs.sort();
        v.insert(
            0,
            (
                0,
                format!(
                    "board version {} jobs {}\n{}",
                    board.version(),
                    board.len(),
                    jobs.join("\n")
                ),
            ),
        );
        let mut ships: Vec<String> = world
            .query::<(&Ship, &sim::ships::Visit)>()
            .iter(world)
            .map(|(ship, visit)| {
                format!(
                    "{} {:?} {} {}",
                    visit.serial, ship.phase, ship.phase_started, ship.phase_ends
                )
            })
            .collect();
        ships.sort();
        v.insert(0, (0, format!("ships\n{}", ships.join("\n"))));
        let fields = world.resource::<sim::fields::Fields>();
        let mut tiles: Vec<String> = sim::protocol::fields::FieldKind::ALL
            .iter()
            .flat_map(|kind| {
                fields
                    .nonzero(*kind)
                    .map(move |(t, v)| format!("{kind:?} {} {} {v}", t.x, t.z))
            })
            .collect();
        tiles.sort();
        v.push((u64::MAX, format!("fields\n{}", tiles.join("\n"))));
        v
    };
    let ticks = std::env::var("TICKS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(200);
    for i in 0..ticks {
        let a = minds(&mut original);
        let b = minds(&mut loaded);
        if a != b {
            for (x, y) in a.iter().zip(&b) {
                if x != y {
                    let a: Vec<&str> = x.1.split(['\n', ',']).collect();
                    let b: Vec<&str> = y.1.split(['\n', ',']).collect();
                    let at = a.iter().zip(&b).position(|(p, q)| p != q).unwrap_or(0);
                    let from = at.saturating_sub(4);
                    panic!(
                        "after {i} ticks, peon {}:\n  {}\n  {}",
                        x.0,
                        a[from..(at + 12).min(a.len())].join(","),
                        b[from..(at + 12).min(b.len())].join(",")
                    );
                }
            }
            panic!("after {i} ticks: {} peons against {}", a.len(), b.len());
        }
        step(&mut original);
        step(&mut loaded);
    }
}
