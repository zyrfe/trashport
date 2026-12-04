use super::*;
use bevy::ecs::message::Messages;
use build::{BuildPlugin, ObjectIndex};
use clock::ClockPlugin;
use grid::GridPlugin;
use net::NetPlugin;
use protocol::build::BuildCommand;
use protocol::coords::{Rotation, TilePos};
use protocol::defs::{FloorDef, MapDef, ObjectDef};
use protocol::economy::Wallet;
use protocol::feedback::CommandRejected;
use protocol::research::{Bonus, Capability, Effect, ResearchDefs};

const PROJECTS: &str = r#"[
    (id: "a", name: "Alpha", branch: Profile, cost: 10, class: "first",
     effects: [Unlock("sign"), Factor(fuel_flow_rate, 1.5), RoomQuality("snacks", 4)]),
    (id: "b", name: "Beta", branch: Efficiency, cost: 20, requires: ["a"], class: "first",
     effects: [Factor(fuel_flow_rate, 2.0), Bonus(reputation, 3.0), RoomQuality("snacks", 6)]),
    (id: "c", name: "Gamma", branch: Capability, cost: 10, class: "second",
     effects: [Capability(customs), Bonus(reputation, 2.0)]),
    (id: "d", name: "Delta", branch: Capability, cost: 5, class: "first",
     effects: [Unlock("locker"), Unlock("stairs_x"), UnlockRoom("den")]),
    (id: "p", name: "Pie In The Sky", branch: Capability, cost: 50, class: "first",
     effects: [Unlock("future_thing"), Capability(baggage)], planned: true),
]"#;

const CLASSES: &str = r#"(
    classes: [
        (id: "first", name: "First", rewards: (traffic_tier: 1, traffic_multiplier: 1.0)),
        (id: "second", name: "Second", objectives: [ShipsServed(1)],
         rewards: (grant: 100, traffic_tier: 2, traffic_multiplier: 1.2, unlock_objects: ["stairs_x"],
                   unlock_rooms: ["diner", "den"])),
    ],
)"#;

fn object(id: &str, kind: &str) -> ObjectDef {
    // Parsed from RON, so fields added later with defaults need no change here.
    ron::from_str(&format!(
        "(id: {id:?}, name: {id:?}, category: props, footprint: (1, 1), cost: 10, kind: {kind})"
    ))
    .expect("object definition")
}

fn data() -> GameData {
    GameData {
        objects: vec![
            object("lab_bench", "research_bench"),
            object("sign", "plain"),
            object("locker", "plain"),
            object("stairs_x", "plain"),
            object("pump", "fuel_pump"),
        ],
        floors: vec![
            ron::from_str::<FloorDef>(
                r#"(id: "concrete", name: "Concrete", color: (0, 0, 0), cost: 0)"#,
            )
            .unwrap(),
        ],
        maps: vec![
            ron::from_str::<MapDef>(
                r#"(id: "test", name: "Test", size: (32, 32), levels: 1, start_focus: (0.0, 0.0))"#,
            )
            .unwrap(),
        ],
        research: ron::from_str(PROJECTS).expect("projects"),
        profile: ron::from_str(CLASSES).expect("classes"),
        rooms: ron::from_str(ROOMS).expect("room types"),
        ..Default::default()
    }
}

const ROOMS: &str = r#"[
    (id: "snacks", name: "Snack Hut", description: "", color: (0, 0, 0)),
    (id: "den", name: "Den", description: "", color: (0, 0, 0)),
    (id: "diner", name: "Diner", description: "", color: (0, 0, 0)),
]"#;

fn done<'a>(ids: &'a [&'a str]) -> impl Fn(&str) -> bool + 'a {
    move |id| ids.contains(&id)
}

// ---------------------------------------------------------------------------
// Rules

#[test]
fn points_follow_funding_and_benches() {
    let one = [1.0];
    assert_eq!(rules::points_per_day(Funding::Off, &one, 1.0), 0.0);
    assert_eq!(rules::points_per_day(Funding::Low, &one, 1.0), 12.0);
    assert_eq!(rules::points_per_day(Funding::Normal, &one, 1.0), 24.0);
    assert_eq!(rules::points_per_day(Funding::High, &one, 1.0), 36.0);
    assert_eq!(rules::points_per_day(Funding::Normal, &[], 1.0), 0.0);
    // Each extra bench adds less than the one before.
    let normal = |n: usize| rules::points_per_day(Funding::Normal, &vec![1.0; n], 1.0);
    assert!((normal(2) - 24.0 * 1.6).abs() < 1e-4);
    assert!((normal(3) - 24.0 * 1.96).abs() < 1e-4);
    assert!(normal(3) - normal(2) < normal(2) - normal(1));
    // Research speed multiplies; a staffed bench counts first and fastest.
    assert_eq!(rules::points_per_day(Funding::Normal, &one, 1.25), 30.0);
    let staffed = rules::bench_speed(true);
    assert!(staffed > 1.0);
    assert!(
        (rules::points_per_day(Funding::Normal, &[1.0, staffed], 1.0) - 24.0 * (staffed + 0.6))
            .abs()
            < 1e-4
    );
    // Higher funding costs more per point.
    let per_point = |f: Funding| tuning::cost_per_day(f).0 as f32 / tuning::points_per_bench_day(f);
    assert!(per_point(Funding::Low) < per_point(Funding::Normal));
    assert!(per_point(Funding::Normal) < per_point(Funding::High));
}

#[test]
fn prerequisites_class_and_planned_gate_projects() {
    let data = data();
    let status = |id: &str, ids: &[&str], class: u8| {
        rules::project_status(
            &data,
            data.research.project(id).unwrap(),
            &done(ids),
            ClassRank(class),
        )
    };
    assert_eq!(status("a", &[], 0), ProjectStatus::Available);
    assert_eq!(
        status("b", &[], 0),
        ProjectStatus::NeedsPrerequisites(vec!["a".into()])
    );
    assert_eq!(status("b", &["a"], 0), ProjectStatus::Available);
    assert_eq!(status("b", &["a", "b"], 0), ProjectStatus::Completed);
    assert_eq!(status("c", &[], 0), ProjectStatus::NeedsClass(ClassRank(1)));
    assert_eq!(status("c", &[], 1), ProjectStatus::Available);
    assert_eq!(status("p", &[], 1), ProjectStatus::Planned);
    let all = rules::statuses(&data, &done(&[]), ClassRank(0));
    assert_eq!(all.len(), 5);
}

#[test]
fn each_effect_type_applies() {
    let data = data();
    // Nothing done: neutral modifiers, no capabilities.
    let (modifiers, capabilities) = rules::granted(&data, &done(&[]));
    assert_eq!(modifiers, Modifiers::default());
    assert!(capabilities.flags.is_empty());

    // Factor and bonus.
    let (modifiers, _) = rules::granted(&data, &done(&["a"]));
    assert_eq!(modifiers.get(Factor::FuelFlowRate), 1.5);
    assert_eq!(modifiers.get(Bonus::Reputation), 0.0);
    // Capability.
    let (modifiers, capabilities) = rules::granted(&data, &done(&["c"]));
    assert!(capabilities.has(Capability::Customs));
    assert!(!capabilities.has(Capability::Baggage));
    assert_eq!(modifiers.get(Bonus::Reputation), 2.0);
    assert_eq!(modifiers.get(Factor::FuelFlowRate), 1.0);
    // Unlock.
    let unlocks =
        |ids: &[&str], class: u8| rules::object_unlocks(&data, &done(ids), ClassRank(class));
    assert!(!unlocks(&[], 0).is_unlocked("sign"));
    assert!(unlocks(&["a"], 0).is_unlocked("sign"));
    // A planned project grants nothing even if somehow marked done.
    let (_, capabilities) = rules::granted(&data, &done(&["p"]));
    assert!(!capabilities.has(Capability::Baggage));
}

#[test]
fn modifiers_accumulate_across_projects() {
    let data = data();
    let (modifiers, _) = rules::granted(&data, &done(&["a", "b", "c"]));
    // Factors multiply, bonuses add, whatever order they were completed in.
    assert!((modifiers.get(Factor::FuelFlowRate) - 3.0).abs() < 1e-6);
    assert!((modifiers.get(Bonus::Reputation) - 5.0).abs() < 1e-6);
    let (reversed, _) = rules::granted(&data, &done(&["c", "b", "a"]));
    assert_eq!(modifiers, reversed);
    // Untouched keys stay neutral, and each kind has its own neutral value.
    assert_eq!(modifiers.get(Factor::WearRate), 1.0);
    assert_eq!(modifiers.get(Bonus::Appeal), 0.0);
}

#[test]
fn objects_lock_by_research_and_class() {
    let data = data();
    let start = rules::object_unlocks(&data, &done(&[]), ClassRank(0));
    // No rule: unlocked from the start.
    assert!(start.is_unlocked("lab_bench") && start.is_unlocked("pump"));
    assert!(start.unlocked.contains("pump"));
    // Planned projects lock nothing, and unknown objects are not listed.
    assert!(start.is_unlocked("future_thing"));
    assert!(!start.locked.contains_key("future_thing"));
    // Locked by a project.
    let sign = start.lock("sign").unwrap();
    assert_eq!(
        sign.reason(&data.research, &data.profile),
        "Needs research: Alpha"
    );
    // Locked by a project or a class.
    let stairs = start.lock("stairs_x").unwrap();
    assert_eq!(
        stairs.reason(&data.research, &data.profile),
        "Needs research: Delta, or port class: Second"
    );
    let at_second = rules::object_unlocks(&data, &done(&[]), ClassRank(1));
    assert!(at_second.is_unlocked("stairs_x"));
    assert!(!at_second.is_unlocked("locker"));
    let after_delta = rules::object_unlocks(&data, &done(&["d"]), ClassRank(0));
    assert!(after_delta.is_unlocked("stairs_x") && after_delta.is_unlocked("locker"));
}

// ---------------------------------------------------------------------------
// The lab

#[test]
fn queue_rules() {
    let data = data();
    let class = ClassRank(0);
    let mut lab = Lab::default();
    let apply = |lab: &mut Lab, command: ResearchCommand| lab.apply(&command, &data, class);

    // Beta needs Alpha.
    assert_eq!(
        apply(&mut lab, ResearchCommand::SetActive(Some("b".into()))),
        Err("Beta needs research: Alpha".into())
    );
    assert_eq!(
        apply(&mut lab, ResearchCommand::Enqueue("b".into())),
        Err("Beta needs research: Alpha first".into())
    );
    assert!(apply(&mut lab, ResearchCommand::Enqueue("a".into())).is_ok());
    assert!(apply(&mut lab, ResearchCommand::Enqueue("b".into())).is_ok());
    assert!(apply(&mut lab, ResearchCommand::Enqueue("d".into())).is_ok());
    assert_eq!(lab.queue, ["a", "b", "d"]);
    assert!(apply(&mut lab, ResearchCommand::Enqueue("a".into())).is_err());
    // Class and planned gates.
    assert_eq!(
        apply(&mut lab, ResearchCommand::Enqueue("c".into())),
        Err("Gamma needs port class: Second".into())
    );
    // Reordering may not put a project before its prerequisite.
    assert_eq!(
        apply(
            &mut lab,
            ResearchCommand::MoveInQueue {
                project: "b".into(),
                index: 0,
            }
        ),
        Err("Beta cannot go before Alpha".into())
    );
    assert_eq!(lab.queue, ["a", "b", "d"]);
    assert!(
        apply(
            &mut lab,
            ResearchCommand::MoveInQueue {
                project: "d".into(),
                index: 0,
            }
        )
        .is_ok()
    );
    assert_eq!(lab.queue, ["d", "a", "b"]);
    // Taking Alpha out takes Beta with it.
    assert!(apply(&mut lab, ResearchCommand::Dequeue("a".into())).is_ok());
    assert_eq!(lab.queue, ["d"]);
    assert!(apply(&mut lab, ResearchCommand::Dequeue("a".into())).is_err());

    // Choosing a project sets the current one aside at the front of the queue.
    assert!(apply(&mut lab, ResearchCommand::SetActive(Some("a".into()))).is_ok());
    assert!(apply(&mut lab, ResearchCommand::Enqueue("b".into())).is_ok());
    assert_eq!(lab.active.as_deref(), Some("a"));
    lab.progress.insert("a".into(), 4.0);
    assert!(apply(&mut lab, ResearchCommand::SetActive(Some("d".into()))).is_ok());
    assert_eq!(lab.active.as_deref(), Some("d"));
    assert_eq!(lab.queue, ["a", "b"]);
    assert_eq!(lab.progress["a"], 4.0, "progress is kept");
    // Beta is still behind Alpha, which is ahead of it in the queue.
    assert!(lab.queue_ok(&data));

    assert!(apply(&mut lab, ResearchCommand::ClearQueue).is_ok());
    assert!(lab.queue.is_empty());
    // Dropping the active project drops what was queued behind it.
    assert!(apply(&mut lab, ResearchCommand::SetActive(Some("a".into()))).is_ok());
    assert!(apply(&mut lab, ResearchCommand::Enqueue("b".into())).is_ok());
    assert_eq!(lab.queue, ["d", "b"], "Delta was set aside to the front");
    assert!(apply(&mut lab, ResearchCommand::SetActive(None)).is_ok());
    assert_eq!(lab.active, None);
    assert_eq!(lab.queue, ["d"]);
    assert!(lab.progress.contains_key("a"), "progress is kept");
    assert!(apply(&mut lab, ResearchCommand::SetFunding(Funding::High)).is_ok());
    assert_eq!(lab.funding, Funding::High);
}

#[test]
fn planned_projects_cannot_be_researched() {
    let data = data();
    let mut lab = Lab::default();
    assert_eq!(
        lab.apply(
            &ResearchCommand::SetActive(Some("p".into())),
            &data,
            ClassRank(1)
        ),
        Err("Pie In The Sky is coming later".into())
    );
    assert!(
        lab.apply(&ResearchCommand::Enqueue("p".into()), &data, ClassRank(1))
            .is_err()
    );
    // Even with points to spare, nothing starts it.
    lab.queue.push("p".into());
    lab.points = 1000.0;
    assert!(lab.advance(&data, ClassRank(1)).is_empty());
    assert_eq!(lab.active, None);
    assert!(!lab.is_done("p"));
}

#[test]
fn points_complete_projects_in_turn() {
    let data = data();
    // Points banked with nothing active stay banked.
    let mut lab = Lab {
        points: 25.0,
        ..default()
    };
    assert!(lab.advance(&data, ClassRank(0)).is_empty());
    assert_eq!(lab.points, 25.0);
    // Then go into the active project; the overflow runs on to the next.
    lab.apply(
        &ResearchCommand::SetActive(Some("a".into())),
        &data,
        ClassRank(0),
    )
    .unwrap();
    lab.apply(&ResearchCommand::Enqueue("b".into()), &data, ClassRank(0))
        .unwrap();
    assert_eq!(lab.advance(&data, ClassRank(0)), ["a"]);
    assert_eq!(lab.active.as_deref(), Some("b"));
    assert!((lab.progress["b"] - 15.0).abs() < 1e-9);
    assert_eq!(lab.points, 0.0);
    lab.points = 4.0;
    assert!(lab.advance(&data, ClassRank(0)).is_empty());
    lab.points = 1.0;
    assert_eq!(lab.advance(&data, ClassRank(0)), ["b"]);
    assert_eq!(lab.completed, ["a", "b"]);
    assert_eq!(lab.active, None);
    assert!(!lab.progress.contains_key("b"));
    let state = lab.snapshot(&data, ClassRank(0));
    assert_eq!(state.status["b"], ProjectStatus::Completed);
    assert!(state.is_completed("a"));
}

// ---------------------------------------------------------------------------
// Data

#[test]
fn validation_catches_bad_trees() {
    let good = data();
    assert_eq!(rules::validate(&good), Ok(()));
    let with = |text: &str| {
        let mut data = data();
        data.research = ron::from_str::<ResearchDefs>(text).unwrap();
        rules::validate(&data)
    };
    let cycle = with(
        r#"[(id: "x", name: "X", branch: Profile, cost: 1, class: "first", requires: ["y"]),
            (id: "y", name: "Y", branch: Profile, cost: 1, class: "first", requires: ["x"])]"#,
    );
    assert!(cycle.unwrap_err().contains("loop"));
    let unknown = with(
        r#"[(id: "x", name: "X", branch: Profile, cost: 1, class: "first", requires: ["nope"])]"#,
    );
    assert!(unknown.unwrap_err().contains("unknown project `nope`"));
    let bad_object = with(
        r#"[(id: "x", name: "X", branch: Profile, cost: 1, class: "first", effects: [Unlock("nope")])]"#,
    );
    assert!(bad_object.unwrap_err().contains("unknown object `nope`"));
    let bad_class = with(r#"[(id: "x", name: "X", branch: Profile, cost: 1, class: "nowhere")]"#);
    assert!(bad_class.unwrap_err().contains("unknown class"));
    let needs_planned = with(
        r#"[(id: "x", name: "X", branch: Profile, cost: 1, class: "first", planned: true),
            (id: "y", name: "Y", branch: Profile, cost: 1, class: "first", requires: ["x"])]"#,
    );
    assert!(needs_planned.unwrap_err().contains("planned"));
    let duplicate = with(
        r#"[(id: "x", name: "X", branch: Profile, cost: 1, class: "first"),
            (id: "x", name: "X", branch: Profile, cost: 1, class: "first")]"#,
    );
    assert!(duplicate.unwrap_err().contains("duplicate"));
    let zero = with(
        r#"[(id: "x", name: "X", branch: Profile, cost: 1, class: "first", effects: [Factor(wear_rate, 0.0)])]"#,
    );
    assert!(zero.is_err());
}

fn repository_data() -> GameData {
    let root = content::find_assets_root().expect("assets folder");
    content::load_game_data(&root).expect("valid data")
}

/// The real tree: valid, every researchable project reachable at the top
/// class, three branches, and the right things locked at the start.
#[test]
fn repository_tree_is_sound() {
    let data = repository_data();
    rules::validate(&data).expect("research.ron is valid");
    let projects = &data.research.projects;
    assert!(projects.len() >= 25, "about 25 projects");
    for branch in protocol::research::Branch::ALL {
        assert!(
            projects.iter().filter(|p| p.branch == branch).count() >= 5,
            "{branch:?} has projects"
        );
    }
    for class in 0..data.profile.classes.len() as u8 {
        assert!(
            data.research
                .opened_by(ClassRank(class), &data.profile)
                .count()
                >= 3,
            "class {class} opens research"
        );
    }
    // Research everything that can be, as a port at the top class would.
    let top = data.profile.top();
    let mut lab = Lab::default();
    loop {
        let next = projects.iter().find(|p| {
            rules::project_status(&data, p, &lab.done_fn(), top) == ProjectStatus::Available
        });
        let Some(next) = next else {
            break;
        };
        lab.completed.push(next.id.clone());
    }
    for p in projects {
        assert_eq!(lab.is_done(&p.id), !p.planned, "{} reachable", p.id);
    }
    // Planned projects name things that do not exist yet; researchable ones
    // only things that do.
    for p in projects.iter().filter(|p| !p.planned) {
        for object in p.unlocks() {
            assert!(data.object(object).is_some(), "{} unlocks {object}", p.id);
        }
    }

    // The gas-station kit is open from the start; the rest is not.
    let start = rules::object_unlocks(&data, &done(&[]), ClassRank::FIRST);
    for kit in [
        "landing_pad",
        "fuel_pump",
        "fuel_tank",
        "drink_cabinet",
        "trash_bin",
        "pad_light",
        "research_bench",
        // Kept open: existing tests and the demo build them on a new port.
        "food_cabinet",
        "bench",
    ] {
        assert!(start.is_unlocked(kit), "{kit} is unlocked from the start");
    }
    for locked in ["neon_sign", "staff_locker", "pest_trap", "stairs"] {
        assert!(!start.is_unlocked(locked), "{locked} starts locked");
    }
    // Each locked object opens with a cheap first-class project, the
    // second class, or the class that opens a room type it furnishes.
    for (object, lock) in &start.locked {
        let cheap = lock.projects.iter().any(|id| {
            let p = data.research.project(id).unwrap();
            p.cost <= 30 && data.profile.rank_of(&p.class) == Some(ClassRank::FIRST)
        });
        let def = data.object(object).unwrap();
        let furnishes = lock.class.is_some_and(|class| {
            let rewards = &data.profile.class(class).unwrap().rewards;
            rewards.unlock_rooms.iter().any(|room| {
                let room = data.room_type(room).unwrap();
                room.required.iter().any(|need| def.has_tag(&need.tag))
                    || room.optional.iter().any(|extra| def.has_tag(&extra.tag))
            })
        });
        assert!(
            cheap || lock.class == Some(ClassRank(1)) || furnishes,
            "{object} opens early, or with its room"
        );
    }

    // The snack bar and workshop start open. The staff room opens with a cheap
    // first project, the diner, lounge and restroom at Truck Stop, and the shop
    // and back kitchen at Waystation.
    let rooms = rules::room_unlocks(&data, &done(&[]), ClassRank::FIRST);
    assert_eq!(rooms.unlocked.len() + rooms.locked.len(), data.rooms.len());
    assert!(rooms.is_unlocked("snack_bar"));
    assert!(rooms.is_unlocked("workshop"), "the Tinker Shed opens with the Tinkering Bench");
    let staff_room = rooms.lock("staff_room").expect("the staff room starts locked");
    assert!(staff_room.projects.iter().any(|id| {
        let p = data.research.project(id).unwrap();
        p.cost <= 30 && data.profile.rank_of(&p.class) == Some(ClassRank::FIRST)
    }));
    for (room, class) in [
        ("diner", 1),
        ("lounge", 1),
        ("restroom", 1),
        ("shop", 2),
        ("kitchen", 2),
    ] {
        assert_eq!(
            rooms.lock(room).and_then(|lock| lock.class),
            Some(ClassRank(class)),
            "{room} opens with class {class}"
        );
        assert!(
            rules::room_unlocks(&data, &done(&[]), ClassRank(class)).is_unlocked(room),
            "{room}"
        );
    }
    // Every room type a class opens can be improved by research.
    let improved: std::collections::BTreeSet<&str> = projects
        .iter()
        .filter(|p| !p.planned)
        .flat_map(|p| p.effects.iter())
        .filter_map(|e| match e {
            Effect::RoomQuality(room, points) if *points > 0 => Some(room.as_str()),
            _ => None,
        })
        .collect();
    for room in ["diner", "lounge", "restroom", "shop", "workshop", "kitchen"] {
        assert!(improved.contains(room), "research improves {room}");
    }
    // The passenger lounge is real now; the other placeholders stay planned.
    assert!(!data.research.project("passenger_lounge").unwrap().planned);
    for planned in ["hazmat_permit", "customs_desk", "baggage_handling", "ammonia_suites"] {
        assert!(data.research.project(planned).unwrap().planned, "{planned}");
    }
    let modifiers_used: std::collections::BTreeSet<Factor> = projects
        .iter()
        .flat_map(|p| p.effects.iter())
        .filter_map(|e| match e {
            Effect::Factor(f, _) => Some(*f),
            _ => None,
        })
        .collect();
    for factor in Factor::ALL {
        assert!(
            modifiers_used.contains(&factor),
            "{factor:?} is used by a project"
        );
    }
}

// ---------------------------------------------------------------------------
// In an app

fn app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        NetPlugin::default(),
        ClockPlugin,
        GridPlugin {
            map: Some("test".into()),
        },
        BuildPlugin,
        ResearchPlugin,
    ))
    .insert_resource(data());
    app.finish();
    app.cleanup();
    app.update();
    app
}

fn send<M: Message>(app: &mut App, message: M) {
    app.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message,
    });
    app.update();
}

fn place(app: &mut App, def: &str, x: i32) {
    send(
        app,
        BuildCommand::PlaceObject {
            def: def.into(),
            origin: TilePos::new(x, 2, 0),
            rotation: Rotation::default(),
        },
    );
}

fn ticks(app: &mut App, n: u64) {
    for _ in 0..n {
        app.world_mut().run_schedule(FixedUpdate);
    }
}

fn state(app: &App) -> &ResearchState {
    app.world().resource::<ResearchState>()
}

/// Counts every money request, as the economy will see them, and pays them.
#[derive(Resource, Default)]
struct Requests(Vec<MoneyRequest>);

fn economy_stand_in(mut request: On<MoneyRequest>, mut seen: ResMut<Requests>) {
    request.event_mut().pay();
    seen.0.push(request.event().clone());
}

/// The research app with the real economy answering money requests.
fn app_with_economy() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        NetPlugin::default(),
        ClockPlugin,
        GridPlugin {
            map: Some("test".into()),
        },
        BuildPlugin,
        economy::EconomyPlugin,
        ResearchPlugin,
    ))
    .insert_resource(data());
    app.finish();
    app.cleanup();
    app.update();
    app
}

fn ledger(app: &App) -> &protocol::economy::Ledger {
    app.world().resource::<protocol::economy::Ledger>()
}

#[test]
fn benches_make_points_while_funding_is_paid() {
    let mut app = app_with_economy();
    app.insert_resource(Wallet {
        balance: Money::credits(1000),
    });
    // No bench: no points and no charge.
    ticks(&mut app, TICKS_PER_DAY / 4);
    app.update();
    assert_eq!(state(&app).points, 0.0);
    assert_eq!(
        app.world().resource::<Wallet>().balance,
        Money::credits(1000)
    );

    place(&mut app, "lab_bench", 2);
    // The bench itself costs 10.
    assert_eq!(
        app.world().resource::<Wallet>().balance,
        Money::credits(990)
    );
    app.world_mut().resource_mut::<Wallet>().balance = Money::credits(1000);
    ticks(&mut app, TICKS_PER_DAY);
    let s = state(&app);
    assert_eq!(s.benches, 1);
    assert_eq!(s.points_per_day, 24.0);
    assert!(
        (s.points - 24.0).abs() < 0.05,
        "a day of points: {}",
        s.points
    );
    assert_eq!(s.cost_per_day, Money::credits(350));
    // Funding is paid hourly through the economy, booked as research: a
    // day's worth, give or take the hour still running.
    let spent = Money::credits(1000) - app.world().resource::<Wallet>().balance;
    assert!(
        spent >= Money::credits(340) && spent <= Money::credits(350),
        "spent {spent}"
    );
    assert_eq!(ledger(&app).all_time.research, spent, "every credit is booked");

    // A second bench adds less than the first.
    place(&mut app, "lab_bench", 4);
    ticks(&mut app, 1);
    assert!((state(&app).points_per_day - 38.4).abs() < 1e-3);

    // Funding off: no points, no charge.
    send(&mut app, ResearchCommand::SetFunding(Funding::Off));
    assert_eq!(state(&app).funding, Funding::Off, "published while paused");
    let (points, balance) = (state(&app).points, app.world().resource::<Wallet>().balance);
    ticks(&mut app, TICKS_PER_DAY / 2);
    assert_eq!(state(&app).points, points);
    let after = app.world().resource::<Wallet>().balance;
    assert!(
        balance - after <= Money::credits(25),
        "only the hour already run up"
    );
}

#[test]
fn unpaid_funding_stops_points_until_paid() {
    let mut app = app_with_economy();
    place(&mut app, "lab_bench", 2);
    app.world_mut().resource_mut::<Wallet>().balance = Money::credits(5);
    ticks(&mut app, tuning::CHARGE_TICKS * 2);
    assert!(state(&app).unpaid, "the wallet could not cover an hour");
    let stalled = state(&app).points;
    ticks(&mut app, tuning::CHARGE_TICKS * 2);
    assert_eq!(state(&app).points, stalled, "no points while unpaid");
    assert_eq!(ledger(&app).all_time.research, Money::ZERO, "nothing was paid");
    app.world_mut().resource_mut::<Wallet>().balance = Money::credits(500);
    ticks(&mut app, tuning::CHARGE_TICKS);
    assert!(!state(&app).unpaid);
    assert!(state(&app).points > stalled);
    assert!(ledger(&app).all_time.research > Money::ZERO);
}

/// With nothing owning a wallet, research is free: points come, nothing is
/// charged, and nothing touches a wallet behind the ledger's back.
#[test]
fn a_bench_with_a_researcher_at_it_works_faster() {
    let mut app = app();
    place(&mut app, "lab_bench", 2);
    ticks(&mut app, 2);
    assert_eq!(state(&app).points_per_day, 24.0);
    let bench = app
        .world()
        .resource::<build::ObjectIndex>()
        .top_at(TilePos::new(2, 2, 0))
        .expect("the bench");
    // The staff crate marks a bench while a researcher works it.
    app.world_mut()
        .entity_mut(bench)
        .insert(protocol::rooms::Operated);
    ticks(&mut app, 2);
    assert_eq!(
        state(&app).points_per_day,
        24.0 * tuning::STAFFED_BENCH_FACTOR
    );
    app.world_mut()
        .entity_mut(bench)
        .remove::<protocol::rooms::Operated>();
    ticks(&mut app, 2);
    assert_eq!(state(&app).points_per_day, 24.0);
}

#[test]
fn without_an_economy_research_is_free() {
    let mut app = app();
    app.insert_resource(Wallet {
        balance: Money::credits(5),
    });
    place(&mut app, "lab_bench", 2);
    ticks(&mut app, tuning::CHARGE_TICKS * 3);
    assert!(!state(&app).unpaid);
    assert!(state(&app).points > 0.0);
    assert_eq!(
        app.world().resource::<Wallet>().balance,
        Money::credits(5),
        "no fallback moves the wallet"
    );
}

#[test]
fn funding_goes_through_the_money_request() {
    let mut app = app();
    app.init_resource::<Requests>()
        .add_observer(economy_stand_in)
        .insert_resource(Wallet {
            balance: Money::credits(1000),
        });
    place(&mut app, "lab_bench", 2);
    ticks(&mut app, TICKS_PER_DAY);
    let requests = &app.world().resource::<Requests>().0;
    assert_eq!(requests.len() as u64, TICKS_PER_DAY / tuning::CHARGE_TICKS);
    assert!(
        requests
            .iter()
            .all(|r| { r.reason == MoneyReason::ResearchFunding && r.amount > Money::ZERO })
    );
    let total: Money = requests.iter().map(|r| r.amount).sum();
    assert!(total > Money::credits(330) && total <= Money::credits(350));
    assert_eq!(
        app.world().resource::<Wallet>().balance,
        Money::credits(1000),
        "the handler, not the fallback, moved the money"
    );
}

#[test]
fn commands_drive_projects_to_completion() {
    let mut app = app();
    place(&mut app, "lab_bench", 2);
    send(&mut app, ResearchCommand::SetActive(Some("d".into())));
    send(&mut app, ResearchCommand::Enqueue("a".into()));
    assert_eq!(state(&app).active.as_deref(), Some("d"));
    assert_eq!(state(&app).queue, ["a"]);
    // Delta (5) then Alpha (10) at 24 a day: done inside 16 hours.
    ticks(&mut app, TICKS_PER_DAY * 2 / 3);
    let s = state(&app);
    assert_eq!(s.completed, ["d", "a"]);
    assert_eq!(s.active, None);
    assert!(s.points > 0.0, "the rest is banked");
    let modifiers = app.world().resource::<Modifiers>();
    assert_eq!(modifiers.get(Factor::FuelFlowRate), 1.5);
    let unlocks = app.world().resource::<ObjectUnlocks>();
    assert!(unlocks.is_unlocked("sign") && unlocks.is_unlocked("locker"));
    // Both completions were announced.
    let messages = app
        .world()
        .resource::<Messages<ToClients<ResearchCompleted>>>();
    let names: Vec<String> = messages
        .get_cursor()
        .read(messages)
        .map(|m| m.message.name.clone())
        .collect();
    assert!(names.contains(&"Delta".to_owned()) && names.contains(&"Alpha".to_owned()));
}

#[test]
fn locked_objects_are_refused_until_researched() {
    let mut app = app();
    let built = |app: &App| app.world().resource::<ObjectIndex>().len();
    // The server's own commands are exempt by default.
    place(&mut app, "sign", 10);
    assert_eq!(built(&app), 1);
    send(
        &mut app,
        BuildCommand::RemoveObject {
            tile: TilePos::new(10, 2, 0),
        },
    );
    assert_eq!(built(&app), 0);

    // Held to the locks like a player.
    app.world_mut()
        .resource_mut::<ResearchRules>()
        .exempt_server = false;
    place(&mut app, "sign", 10);
    assert_eq!(built(&app), 0, "Alpha is not done");
    place(&mut app, "pump", 12);
    assert_eq!(built(&app), 1, "objects with no rule build");
    app.world_mut()
        .resource_mut::<Lab>()
        .completed
        .push("a".into());
    place(&mut app, "sign", 10);
    assert_eq!(built(&app), 2, "unlocked by research");

    // A player's command is always held to them.
    app.world_mut()
        .resource_mut::<ResearchRules>()
        .exempt_server = true;
    let player = app.world_mut().spawn_empty().id();
    app.world_mut().write_message(FromClient {
        client_id: ClientId::Client(player),
        message: BuildCommand::PlaceObject {
            def: "locker".into(),
            origin: TilePos::new(14, 2, 0),
            rotation: Rotation::default(),
        },
    });
    app.update();
    assert_eq!(built(&app), 2, "Delta is not done");
}

#[test]
fn effects_read_from_ron() {
    let effects: Vec<Effect> = ron::from_str(
        r#"[Unlock("neon_sign"), Factor(fuel_flow_rate, 1.25), Bonus(reputation, 3.0), Capability(customs)]"#,
    )
    .unwrap();
    assert_eq!(
        effects,
        [
            Effect::Unlock("neon_sign".into()),
            Effect::Factor(Factor::FuelFlowRate, 1.25),
            Effect::Bonus(Bonus::Reputation, 3.0),
            Effect::Capability(Capability::Customs),
        ]
    );
}

// ---------------------------------------------------------------------------
// Rooms

#[test]
fn rooms_lock_by_research_and_class() {
    let data = data();
    let unlocks = |ids: &[&str], class: u8| rules::room_unlocks(&data, &done(ids), ClassRank(class));
    let start = unlocks(&[], 0);
    // No rule: open from the start.
    assert!(start.is_unlocked("snacks"));
    assert!(start.unlocked.contains("snacks"));
    assert_eq!(
        start.lock("den").unwrap().reason(&data.research, &data.profile),
        "Needs research: Delta, or port class: Second"
    );
    assert_eq!(
        start.lock("diner").unwrap().reason(&data.research, &data.profile),
        "Needs port class: Second"
    );
    let after_delta = unlocks(&["d"], 0);
    assert!(after_delta.is_unlocked("den") && !after_delta.is_unlocked("diner"));
    let at_second = unlocks(&[], 1);
    assert!(at_second.is_unlocked("den") && at_second.is_unlocked("diner"));
    assert!(at_second.locked.is_empty());
}

#[test]
fn research_quality_adds_up_per_room_type() {
    let data = data();
    assert!(rules::room_quality(&data, &done(&[])).is_empty());
    assert_eq!(rules::room_quality(&data, &done(&["a"]))["snacks"], 4);
    assert_eq!(rules::room_quality(&data, &done(&["a", "b"]))["snacks"], 10);
    // Planned projects grant nothing.
    let mut planned = data.clone();
    planned.research.projects[0].planned = true;
    assert!(rules::room_quality(&planned, &done(&["a"])).is_empty());
}

#[test]
fn validation_checks_room_types() {
    let with = |effect: &str| {
        let mut data = data();
        data.research = ron::from_str::<ResearchDefs>(&format!(
            r#"[(id: "x", name: "X", branch: Profile, cost: 1, class: "first", effects: [{effect}])]"#
        ))
        .unwrap();
        rules::validate(&data)
    };
    assert_eq!(with(r#"UnlockRoom("den")"#), Ok(()));
    assert!(with(r#"UnlockRoom("nope")"#).unwrap_err().contains("unknown room type `nope`"));
    assert!(with(r#"RoomQuality("nope", 3)"#).unwrap_err().contains("unknown room type"));
}

/// The research app with rooms, held to the locks like a player.
fn rooms_app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        NetPlugin::default(),
        ClockPlugin,
        GridPlugin {
            map: Some("test".into()),
        },
        BuildPlugin,
        rooms::RoomsPlugin,
        ResearchPlugin,
    ))
    .insert_resource(data());
    app.finish();
    app.cleanup();
    app.update();
    app.world_mut()
        .resource_mut::<ResearchRules>()
        .exempt_server = false;
    send(
        &mut app,
        BuildCommand::PlaceFloor {
            rect: protocol::coords::TileRect::from_corners(
                TilePos::new(0, 0, 0),
                TilePos::new(20, 20, 0),
            ),
            floor: protocol::build::FloorId(1),
        },
    );
    app
}

fn rejections(app: &mut App) -> Vec<String> {
    app.world_mut()
        .resource_mut::<Messages<CommandRejected>>()
        .drain()
        .map(|r| r.reason)
        .collect()
}

fn designate(app: &mut App, x: i32, kind: &str) -> Result<protocol::rooms::RoomId, String> {
    rejections(app);
    send(
        app,
        protocol::rooms::RoomCommand::Designate {
            rect: protocol::coords::TileRect::from_corners(
                TilePos::new(x, 0, 0),
                TilePos::new(x + 2, 2, 0),
            ),
            kind: kind.into(),
            name: None,
        },
    );
    if let Some(reason) = rejections(app).into_iter().next() {
        return Err(reason);
    }
    app.world()
        .resource::<rooms::RoomMap>()
        .at(TilePos::new(x, 0, 0))
        .ok_or_else(|| "no room".to_owned())
}

#[test]
fn locked_room_types_are_refused_until_unlocked() {
    let mut app = rooms_app();
    let published = |app: &App| app.world().resource::<RoomUnlocks>().clone();
    assert!(published(&app).is_unlocked("snacks"));
    assert!(!published(&app).is_unlocked("den"));
    assert_eq!(
        designate(&mut app, 0, "diner"),
        Err("Diner: Needs port class: Second".to_owned())
    );
    let snacks = designate(&mut app, 0, "snacks").expect("open from the start");
    // Changing a room to a locked type is refused too.
    rejections(&mut app);
    send(
        &mut app,
        protocol::rooms::RoomCommand::SetType {
            room: snacks,
            kind: "den".into(),
        },
    );
    assert_eq!(
        rejections(&mut app),
        ["Den: Needs research: Delta, or port class: Second"]
    );
    // Research Delta: the den opens, for new rooms and for a change of type.
    place(&mut app, "lab_bench", 10);
    send(&mut app, ResearchCommand::SetActive(Some("d".into())));
    app.world_mut().resource_mut::<Lab>().points = 10.0;
    ticks(&mut app, 1);
    app.update();
    assert!(published(&app).is_unlocked("den"));
    send(
        &mut app,
        protocol::rooms::RoomCommand::SetType {
            room: snacks,
            kind: "den".into(),
        },
    );
    assert!(rejections(&mut app).is_empty());
    assert_eq!(
        app.world().resource::<rooms::Rooms>().get(snacks).unwrap().kind(),
        "den"
    );
    assert!(designate(&mut app, 4, "den").is_ok());
    // The class opens the diner.
    assert!(designate(&mut app, 8, "diner").is_err());
}

#[test]
fn research_quality_reaches_rooms_of_its_type() {
    let mut app = rooms_app();
    let snacks = designate(&mut app, 0, "snacks").unwrap();
    let research_points = |app: &App, room| {
        let entity = app.world().resource::<rooms::Rooms>().entity(room).unwrap();
        app.world()
            .get::<protocol::rooms::RoomStats>(entity)
            .unwrap()
            .quality
            .research
    };
    ticks(&mut app, 1);
    app.update();
    assert_eq!(research_points(&app, snacks), 0);
    app.world_mut().resource_mut::<Lab>().completed.push("a".into());
    ticks(&mut app, 1);
    app.update();
    assert_eq!(research_points(&app, snacks), 4, "Alpha improves snack huts");
    // A room designated later gets it too, and more research adds up.
    let second = designate(&mut app, 4, "snacks").unwrap();
    app.world_mut().resource_mut::<Lab>().completed.push("b".into());
    ticks(&mut app, 1);
    app.update();
    assert_eq!(research_points(&app, snacks), 10);
    assert_eq!(research_points(&app, second), 10);
}
