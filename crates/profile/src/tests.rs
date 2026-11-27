use super::*;
use bevy::ecs::message::Messages;
use build::BuildPlugin;
use clock::ClockPlugin;
use grid::GridPlugin;
use net::NetPlugin;
use protocol::build::BuildCommand;
use protocol::clock::TICKS_PER_DAY;
use protocol::coords::{Rotation, TilePos};
use protocol::defs::{FloorDef, MapDef, ObjectDef};
use protocol::economy::Wallet;
use protocol::jobs::StaffRole;
use protocol::profile::{Objective, ReputationSignal};
use protocol::research::Effect;
use research::ResearchPlugin;

const CLASSES: &str = r#"(
    classes: [
        (id: "first", name: "First", rewards: (traffic_tier: 1, traffic_multiplier: 1.0)),
        (id: "second", name: "Second", objectives: [ShipsServed(2), CashEarned(100)],
         rewards: (grant: 500, traffic_tier: 2, traffic_multiplier: 1.2)),
        (id: "third", name: "Third",
         objectives: [ShipsServed(4), LandingPads(1), Installed(object: "sign", count: 1),
                      Research("a"), ResearchCount(1), Appeal(3.0), Reputation(20.0), Staff(0)],
         rewards: (grant: 1000, traffic_tier: 3, traffic_multiplier: 1.5)),
    ],
    appeal: {"sign": 4.0, "light": 1.0},
    appeal_falloff: 0.5,
)"#;

const PROJECTS: &str = r#"[
    (id: "a", name: "Alpha", branch: Profile, cost: 5, class: "first",
     effects: [Bonus(reputation, 4.0), Factor(appeal, 2.0), Factor(ship_arrival_rate, 1.1)]),
]"#;

fn object(id: &str, kind: &str) -> ObjectDef {
    ron::from_str(&format!(
        "(id: {id:?}, name: {id:?}, category: props, footprint: (1, 1), cost: 10, kind: {kind})"
    ))
    .expect("object definition")
}

fn data() -> GameData {
    GameData {
        objects: vec![
            object("pad", "landing_pad"),
            object("sign", "plain"),
            object("light", "plain"),
            object("lab_bench", "research_bench"),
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
        ..Default::default()
    }
}

// ---------------------------------------------------------------------------
// Reputation terms, one at a time

fn tally(good: f64, bad: f64) -> Tally {
    Tally { good, bad }
}

#[test]
fn ship_service_term() {
    let absent = rules::ship_service(None);
    assert!(!absent.present);
    assert_eq!(absent.points, 0.0);
    let quiet = rules::ship_service(Some(&Tally::default()));
    assert!(quiet.present);
    assert_eq!(quiet.points, 0.0, "no ships yet is neutral");
    let good = rules::ship_service(Some(&tally(8.0, 0.0)));
    assert!((good.score - 0.8).abs() < 1e-6);
    assert!((good.points - 0.8 * tuning::SHIP_SERVICE_WEIGHT).abs() < 1e-4);
    let bad = rules::ship_service(Some(&tally(1.0, 7.0)));
    assert!(bad.points < 0.0);
    // Outcomes from traffic counts.
    let mut ships = Tally::default();
    let before = Traffic::default();
    let after = Traffic {
        refuelled: 4,
        short_of_fuel: 2,
        turned_away: 2,
        no_fuel: 1,
        ..default()
    };
    rules::tally_traffic(&mut ships, &before, &after);
    assert_eq!(ships.good, 4.0 + 2.0 * tuning::SHIP_SHORT_GOOD);
    assert_eq!(
        ships.bad,
        2.0 * tuning::SHIP_SHORT_BAD + 2.0 * tuning::SHIP_TURNED_AWAY + tuning::SHIP_NO_FUEL
    );
}

#[test]
fn customer_mood_term() {
    let quiet = rules::customer_mood(&Tally::default());
    assert!(quiet.present);
    assert_eq!(quiet.points, 0.0);
    let happy = rules::customer_mood(&tally(6.0, 2.0));
    assert!((happy.score - 4.0 / 12.0).abs() < 1e-6);
    assert!(happy.points > 0.0);
    assert!(rules::customer_mood(&tally(0.0, 9.0)).points < -0.6 * tuning::CUSTOMER_MOOD_WEIGHT);
}

#[test]
fn cleanliness_term() {
    assert!(!rules::cleanliness(None).present);
    let rating = |rating: u8, surface: u32| Cleanliness {
        rating,
        surface_tiles: surface,
        ..default()
    };
    assert_eq!(rules::cleanliness(Some(&rating(100, 0))).points, 0.0);
    let spotless = rules::cleanliness(Some(&rating(100, 50)));
    assert_eq!(spotless.points, tuning::CLEANLINESS_WEIGHT);
    let neutral = rules::cleanliness(Some(&rating(60, 50)));
    assert_eq!(neutral.points, 0.0);
    let tip = rules::cleanliness(Some(&rating(10, 50)));
    assert_eq!(tip.points, -tuning::CLEANLINESS_WEIGHT);
}

#[test]
fn breakdowns_term() {
    assert!(!rules::breakdowns(None, 3).present);
    let report = WearReport {
        objects: 6,
        ..default()
    };
    assert_eq!(rules::breakdowns(Some(&report), 0).points, 0.0);
    let one = rules::breakdowns(Some(&report), 1);
    assert!(one.points < 0.0 && one.points > -tuning::BREAKDOWNS_WEIGHT);
    assert_eq!(
        rules::breakdowns(Some(&report), 3).points,
        -tuning::BREAKDOWNS_WEIGHT
    );
}

#[test]
fn pests_term() {
    assert!(!rules::pests(false, 0).present);
    assert_eq!(rules::pests(true, 0).points, 0.0);
    assert_eq!(rules::pests(true, 2).points, -0.5 * tuning::PESTS_WEIGHT);
    assert_eq!(rules::pests(true, 40).points, -tuning::PESTS_WEIGHT);
}

#[test]
fn research_term_and_target() {
    assert!(!rules::research(0.0).present);
    let bonus = rules::research(5.0);
    assert!(bonus.present && bonus.points == 5.0);
    let terms = vec![bonus, rules::pests(true, 1)];
    let expected = tuning::BASE_REPUTATION + 5.0 - 0.25 * tuning::PESTS_WEIGHT;
    assert!((rules::reputation_target(&terms) - expected).abs() < 1e-4);
    // Clamped to 0..100.
    assert_eq!(rules::reputation_target(&[rules::research(500.0)]), 100.0);
    assert_eq!(rules::reputation_target(&[rules::research(-500.0)]), 0.0);
}

#[test]
fn reputation_approaches_its_target_slowly() {
    let half_day = rules::approach(35.0, 85.0, TICKS_PER_DAY / 2);
    assert!((half_day - (35.0 + 50.0 * (1.0 - (-1.0f32).exp()))).abs() < 0.01);
    let day = rules::approach(35.0, 85.0, TICKS_PER_DAY);
    assert!(day > half_day && day < 85.0, "never overshoots");
    let one_update = rules::approach(35.0, 85.0, tuning::UPDATE_TICKS);
    assert!(one_update - 35.0 < 1.0, "one update barely moves it");
    // Stepping in updates lands where one long step does.
    let mut stepped = 35.0;
    for _ in 0..(TICKS_PER_DAY / tuning::UPDATE_TICKS) {
        stepped = rules::approach(stepped, 85.0, tuning::UPDATE_TICKS);
    }
    assert!((stepped - day).abs() < 0.05);
    // Down as well as up.
    assert!(rules::approach(80.0, 20.0, TICKS_PER_DAY) < 40.0);
}

#[test]
fn appeal_has_diminishing_returns_per_kind() {
    let data = data();
    let counts = |pairs: &[(&str, u32)]| {
        pairs
            .iter()
            .map(|(id, n)| ((*id).to_owned(), *n))
            .collect::<BTreeMap<_, _>>()
    };
    let neutral = Modifiers::default();
    let appeal = |pairs: &[(&str, u32)]| rules::appeal(&data.profile, &counts(pairs), &neutral).0;
    assert_eq!(appeal(&[]), 0.0);
    assert_eq!(appeal(&[("sign", 1)]), 4.0);
    assert_eq!(appeal(&[("sign", 2)]), 6.0);
    assert_eq!(appeal(&[("sign", 3)]), 7.0);
    assert!(appeal(&[("sign", 100)]) <= 8.0, "a kind's appeal is capped");
    // Kinds add up separately; objects with no appeal add none.
    assert_eq!(appeal(&[("sign", 1), ("light", 2), ("pad", 5)]), 5.5);
    let (_, sources) = rules::appeal(&data.profile, &counts(&[("sign", 2), ("pad", 1)]), &neutral);
    assert_eq!(sources.len(), 1);
    assert_eq!((sources[0].count, sources[0].appeal), (2, 6.0));
    // Research multiplies, then adds.
    let mut boosted = Modifiers::default();
    boosted.apply(&Effect::Factor(Factor::Appeal, 1.5));
    boosted.apply(&Effect::Bonus(Bonus::Appeal, 2.0));
    let (total, _) = rules::appeal(&data.profile, &counts(&[("sign", 1)]), &boosted);
    assert_eq!(total, 8.0);
}

#[test]
fn traffic_factors() {
    let none = rules::traffic(1.0, 0.0, 50.0, 1.0);
    assert!((none.product() - 1.0).abs() < 1e-6);
    let busy = rules::traffic(1.2, 20.0, 100.0, 1.1);
    assert!((busy.appeal - 1.25).abs() < 1e-6);
    assert!((busy.reputation - tuning::REPUTATION_TRAFFIC_MAX).abs() < 1e-6);
    assert!((busy.product() - 1.2 * 1.25 * tuning::REPUTATION_TRAFFIC_MAX * 1.1).abs() < 1e-5);
    assert!(rules::traffic(1.0, 0.0, 0.0, 1.0).product() < 1.0);
}

#[test]
fn every_objective_type() {
    let mut stats = PortStats {
        ships_served: 5,
        cash_earned: Money::credits(1200),
        landing_pads: 2,
        staff: 1,
        research_completed: 1,
        ..default()
    };
    stats.objects.insert("sign".into(), 2);
    let completed = vec!["a".to_owned()];
    let judged = Judged {
        stats: &stats,
        reputation: 44.0,
        appeal: 9.5,
        completed: &completed,
    };
    let check = |objective: Objective, current: f32, met: bool| {
        let progress = rules::evaluate(&objective, &judged);
        assert_eq!(progress.current, current, "{objective:?}");
        assert_eq!(progress.met, met, "{objective:?}");
    };
    check(Objective::ShipsServed(5), 5.0, true);
    check(Objective::ShipsServed(6), 5.0, false);
    check(Objective::Reputation(40.0), 44.0, true);
    check(Objective::Reputation(45.0), 44.0, false);
    check(Objective::Appeal(10.0), 9.5, false);
    check(Objective::LandingPads(2), 2.0, true);
    check(Objective::Staff(2), 1.0, false);
    check(Objective::CashEarned(Money::credits(1200)), 1200.0, true);
    check(Objective::CashEarned(Money::credits(1201)), 1200.0, false);
    check(
        Objective::Installed {
            object: "sign".into(),
            count: 2,
        },
        2.0,
        true,
    );
    check(
        Objective::Installed {
            object: "light".into(),
            count: 1,
        },
        0.0,
        false,
    );
    check(Objective::Research("a".into()), 1.0, true);
    check(Objective::Research("b".into()), 0.0, false);
    check(Objective::ResearchCount(1), 1.0, true);
    check(Objective::ResearchCount(2), 1.0, false);
    let mut stats = stats.clone();
    stats.working_rooms.insert("diner".into(), 2);
    let judged = Judged {
        stats: &stats,
        reputation: 44.0,
        appeal: 9.5,
        completed: &completed,
    };
    let rooms = |kind: &str, count| {
        rules::evaluate(
            &Objective::WorkingRooms {
                kind: kind.into(),
                count,
            },
            &judged,
        )
    };
    assert!(rooms("diner", 2).met);
    assert_eq!(rooms("diner", 3).current, 2.0);
    assert!(!rooms("diner", 3).met);
    assert!(!rooms("shop", 1).met);
    assert_eq!(rooms("shop", 1).target, 1.0);
}

#[test]
fn working_rooms_objective_reads_from_ron() {
    let objective: Objective = ron::from_str(r#"WorkingRooms(kind: "diner", count: 2)"#).unwrap();
    assert_eq!(
        objective,
        Objective::WorkingRooms {
            kind: "diner".into(),
            count: 2
        }
    );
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
        ProfilePlugin,
    ))
    .insert_resource(data());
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

fn profile(app: &App) -> &PortProfile {
    app.world().resource::<PortProfile>()
}

fn place(app: &mut App, def: &str, x: i32) {
    app.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message: BuildCommand::PlaceObject {
            def: def.into(),
            origin: TilePos::new(x, 2, 0),
            rotation: Rotation::default(),
        },
    });
    app.update();
}

/// Pays every money request, as the economy will.
#[derive(Resource, Default)]
struct Paid(Vec<MoneyRequest>);

fn economy_stand_in(
    mut request: On<MoneyRequest>,
    mut paid: ResMut<Paid>,
    mut wallet: ResMut<Wallet>,
) {
    request.event_mut().pay();
    wallet.balance += request.delta();
    paid.0.push(request.event().clone());
}

fn grants(app: &App) -> Vec<ClassRank> {
    app.world()
        .resource::<Paid>()
        .0
        .iter()
        .filter_map(|r| match r.reason {
            MoneyReason::ClassGrant(class) => Some(class),
            MoneyReason::ResearchFunding | MoneyReason::GuideReward => None,
        })
        .collect()
}

fn announced(app: &App) -> Vec<ClassRank> {
    let messages = app.world().resource::<Messages<ToClients<ClassReached>>>();
    messages
        .get_cursor()
        .read(messages)
        .map(|m| m.message.class)
        .collect()
}

#[test]
fn a_new_port_starts_in_the_first_class() {
    let app = app();
    let p = profile(&app);
    assert_eq!(p.class, ClassRank::FIRST);
    assert_eq!(p.reputation, tuning::START_REPUTATION);
    assert_eq!(p.traffic_tier, 1);
    assert_eq!(p.objectives.len(), 2, "working toward the second class");
    assert_eq!(p.history.len(), 1);
}

#[test]
fn promotion_grants_rewards_once_and_is_never_lost() {
    let mut app = app();
    app.init_resource::<Paid>()
        .add_observer(economy_stand_in)
        .insert_resource(Wallet::default())
        .insert_resource(Traffic::default())
        .insert_resource(Ledger::default());
    ticks(&mut app, tuning::UPDATE_TICKS * 2);
    assert_eq!(profile(&app).class, ClassRank::FIRST, "nothing done yet");

    // The second class wants two ships served and 100 credits taken.
    app.world_mut().resource_mut::<Traffic>().refuelled = 2;
    ticks(&mut app, tuning::UPDATE_TICKS);
    assert_eq!(profile(&app).class, ClassRank::FIRST, "not the cash yet");
    app.world_mut()
        .resource_mut::<Ledger>()
        .all_time
        .landing_fees = Money::credits(100);
    ticks(&mut app, tuning::UPDATE_TICKS);
    let p = profile(&app);
    assert_eq!(p.class, ClassRank(1));
    assert_eq!(p.traffic_tier, 2);
    assert!((p.traffic_factors.class - 1.2).abs() < 1e-6);
    assert_eq!(p.history.len(), 2);
    assert_eq!(p.objectives.len(), 8, "now working toward the third");
    assert_eq!(grants(&app), [ClassRank(1)]);
    assert_eq!(
        app.world().resource::<Wallet>().balance,
        Money::credits(500)
    );
    assert_eq!(announced(&app), [ClassRank(1)]);

    // Still met, but the reward came once.
    ticks(&mut app, TICKS_PER_DAY / 4);
    assert_eq!(grants(&app), [ClassRank(1)]);
    assert_eq!(announced(&app), [ClassRank(1)]);

    // Falling below every objective does not demote.
    *app.world_mut().resource_mut::<Traffic>() = Traffic::default();
    *app.world_mut().resource_mut::<Ledger>() = Ledger::default();
    ticks(&mut app, TICKS_PER_DAY / 4);
    let p = profile(&app);
    assert_eq!(p.class, ClassRank(1));
    assert_eq!(p.stats.ships_served, 0);
    assert!(
        !p.objectives[0].met,
        "the ships objective is lost, the class is not"
    );
}

#[test]
fn one_class_at_a_time() {
    let mut app = app();
    app.insert_resource(Traffic {
        refuelled: 10,
        ..default()
    })
    .insert_resource(Ledger::default());
    app.world_mut()
        .resource_mut::<Ledger>()
        .all_time
        .landing_fees = Money::credits(500);
    place(&mut app, "pad", 2);
    place(&mut app, "sign", 4);
    app.world_mut()
        .resource_mut::<research::Lab>()
        .completed
        .push("a".into());
    ticks(&mut app, 1);
    assert_eq!(
        profile(&app).class,
        ClassRank(1),
        "the first update promotes once"
    );
    ticks(&mut app, tuning::UPDATE_TICKS);
    let p = profile(&app);
    assert_eq!(p.class, ClassRank(2), "the next update promotes again");
    assert!(p.objectives.is_empty(), "the top class");
    assert_eq!(
        p.next_class(&app.world().resource::<GameData>().profile),
        None
    );
    // Research shows: appeal doubled, the bonus in the breakdown, arrivals up.
    assert_eq!(p.appeal, 8.0);
    assert_eq!(p.term(ReputationSignal::Research).unwrap().points, 4.0);
    assert!((p.traffic_factors.research - 1.1).abs() < 1e-6);
    assert!((p.traffic_multiplier - p.traffic_factors.product()).abs() < 1e-6);
    assert_eq!(p.stats.landing_pads, 1);
}

#[test]
fn grants_wait_for_something_to_book_them() {
    let mut app = app();
    app.insert_resource(Wallet::default())
        .insert_resource(Traffic {
            refuelled: 2,
            ..default()
        })
        .insert_resource(Ledger::default());
    app.world_mut()
        .resource_mut::<Ledger>()
        .all_time
        .landing_fees = Money::credits(100);
    ticks(&mut app, 2);
    assert_eq!(profile(&app).class, ClassRank(1));
    assert_eq!(
        app.world().resource::<Wallet>().balance,
        Money::ZERO,
        "never paid unbooked"
    );
    assert_eq!(
        app.world().resource::<Tracker>().unpaid_grants,
        [(ClassRank(1), Money::credits(500))]
    );
    // Once the economy answers, it is paid, once.
    app.init_resource::<Paid>().add_observer(economy_stand_in);
    ticks(&mut app, 3);
    assert_eq!(grants(&app), [ClassRank(1)]);
    assert!(app.world().resource::<Tracker>().unpaid_grants.is_empty());
    assert_eq!(
        app.world().resource::<Wallet>().balance,
        Money::credits(500)
    );
}

/// With the economy in the app the grant is paid on promotion, booked as a
/// grant, once.
#[test]
fn grants_are_paid_and_booked_by_the_economy() {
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
        ProfilePlugin,
    ))
    .insert_resource(data());
    app.finish();
    app.cleanup();
    app.update();
    let start = app.world().resource::<Wallet>().balance;
    app.insert_resource(Traffic {
        refuelled: 2,
        ..default()
    });
    app.world_mut()
        .resource_mut::<Ledger>()
        .all_time
        .landing_fees = Money::credits(100);
    ticks(&mut app, 2);
    assert_eq!(profile(&app).class, ClassRank(1));
    assert!(app.world().resource::<Tracker>().unpaid_grants.is_empty());
    let ledger = app.world().resource::<Ledger>().clone();
    assert_eq!(ledger.all_time.grants, Money::credits(500));
    assert_eq!(ledger.today.grants, Money::credits(500));
    assert_eq!(
        app.world().resource::<Wallet>().balance - start,
        Money::credits(500)
    );
    ticks(&mut app, tuning::UPDATE_TICKS * 3);
    assert_eq!(
        app.world().resource::<Ledger>().all_time.grants,
        Money::credits(500),
        "once"
    );
}

#[test]
fn signals_feed_reputation_when_present() {
    let mut app = app();
    ticks(&mut app, 1);
    let p = profile(&app);
    // Only customer mood (always tracked) is present in a bare app.
    for signal in [
        ReputationSignal::ShipService,
        ReputationSignal::Cleanliness,
        ReputationSignal::Breakdowns,
        ReputationSignal::Pests,
        ReputationSignal::Research,
    ] {
        assert!(!p.term(signal).unwrap().present, "{signal:?} absent");
    }
    assert!(p.term(ReputationSignal::CustomerMood).unwrap().present);
    assert_eq!(p.reputation_target, tuning::BASE_REPUTATION);

    // A spotless port with ships served well.
    app.insert_resource(Cleanliness {
        rating: 100,
        surface_tiles: 100,
        ..default()
    })
    .insert_resource(Traffic {
        refuelled: 8,
        ..default()
    })
    .insert_resource(WearReport {
        objects: 4,
        ..default()
    })
    .insert_resource(PestReport::default());
    ticks(&mut app, tuning::UPDATE_TICKS);
    let p = profile(&app);
    let points = |s| p.term(s).unwrap().points;
    assert!(points(ReputationSignal::ShipService) > 20.0);
    assert_eq!(
        points(ReputationSignal::Cleanliness),
        tuning::CLEANLINESS_WEIGHT
    );
    assert!(p.term(ReputationSignal::Breakdowns).unwrap().present);
    assert_eq!(points(ReputationSignal::Breakdowns), 0.0);
    assert!(p.term(ReputationSignal::Pests).unwrap().present);
    assert!(p.reputation_target > 70.0);
    let start = p.reputation;
    assert!(start < 40.0, "it moves slowly");

    // Over a day reputation climbs most of the way, as the ship memory fades.
    ticks(&mut app, TICKS_PER_DAY);
    let p = profile(&app);
    assert!(p.reputation > start + 15.0, "climbed to {}", p.reputation);
    assert!(p.reputation <= p.reputation_target + 10.0);
}

#[test]
fn customer_thoughts_are_counted_once() {
    let mut app = app();
    let crew = Peon {
        species: "x".into(),
        name: "Crew".into(),
        role: PeonRole::Crew {
            ship: Entity::PLACEHOLDER,
        },
    };
    let staff = Peon {
        role: PeonRole::Staff {
            role: StaffRole::Janitor,
        },
        ..crew.clone()
    };
    let customer = app.world_mut().spawn((crew, PeonStatus::default())).id();
    let janitor = app.world_mut().spawn((staff, PeonStatus::default())).id();
    let think = |app: &mut App, who: Entity, thought: Thought| {
        let now = app.world().resource::<GameClock>().tick;
        let mut status = app.world_mut().get_mut::<PeonStatus>(who).unwrap();
        status.thought = Some(thought);
        status.thought_started = now;
    };
    ticks(&mut app, 1);
    think(&mut app, customer, Thought::Satisfied);
    ticks(&mut app, 1);
    // The same thought, touched again, is not counted again.
    app.world_mut()
        .get_mut::<PeonStatus>(customer)
        .unwrap()
        .needs
        .thirst = 50;
    ticks(&mut app, 1);
    think(&mut app, customer, Thought::TooExpensive);
    ticks(&mut app, 1);
    think(&mut app, customer, Thought::Thirsty);
    // Staff complaints are not customers'.
    think(&mut app, janitor, Thought::Unpaid);
    ticks(&mut app, 1);
    let tracker = app.world().resource::<Tracker>();
    assert_eq!((tracker.customers.good, tracker.customers.bad), (1.0, 1.0));
    assert_eq!(outcome(Thought::OutOfStock), Some(false));
    assert_eq!(outcome(Thought::CannotReach), Some(false));
    assert_eq!(outcome(Thought::NoStaff), Some(false));
    assert_eq!(outcome(Thought::NowhereToSit), Some(false));
    assert_eq!(outcome(Thought::GreatMeal), Some(true));
    assert_eq!(outcome(Thought::Hungry), None);
}

/// Filth and broken machines are judged by the cleanliness and breakdowns
/// terms; the customer mood term leaves those complaints alone so nothing
/// counts twice.
#[test]
fn customer_mood_does_not_count_filth_or_breakdowns_again() {
    for thought in [Thought::Disgusted, Thought::Slipped, Thought::Broken] {
        assert!(thought.is_bad(), "{thought:?} is still a complaint");
        assert_eq!(outcome(thought), None, "{thought:?} counts elsewhere");
    }
    let mut app = app();
    let passenger = app
        .world_mut()
        .spawn((
            Peon {
                species: "x".into(),
                name: "Tourist".into(),
                role: PeonRole::Passenger {
                    ship: Entity::PLACEHOLDER,
                },
            },
            PeonStatus::default(),
        ))
        .id();
    for thought in [Thought::Disgusted, Thought::Broken, Thought::Slipped, Thought::GreatMeal] {
        let now = app.world().resource::<GameClock>().tick;
        let mut status = app.world_mut().get_mut::<PeonStatus>(passenger).unwrap();
        status.thought = Some(thought);
        status.thought_started = now;
        ticks(&mut app, 1);
    }
    let tracker = app.world().resource::<Tracker>();
    assert_eq!(
        (tracker.customers.good, tracker.customers.bad),
        (1.0, 0.0),
        "passengers are customers; only the meal counted"
    );
    // The weights: mood lost what it double counted, the state terms gained
    // a little of it.
    assert_eq!(
        [
            tuning::SHIP_SERVICE_WEIGHT,
            tuning::CUSTOMER_MOOD_WEIGHT,
            tuning::CLEANLINESS_WEIGHT,
            tuning::BREAKDOWNS_WEIGHT,
            tuning::PESTS_WEIGHT,
        ],
        [30.0, 22.0, 18.0, 14.0, 12.0]
    );
}

#[test]
fn working_rooms_count_from_the_replicated_rooms() {
    use protocol::rooms::{Room, RoomId, RoomStatus};
    let mut app = app();
    let room = |id: u32, kind: &str, working: bool| {
        (
            Room {
                id: RoomId(id),
                kind: kind.into(),
                name: kind.into(),
                owner: None,
                level: 0,
            },
            RoomStatus {
                working,
                problems: Vec::new(),
            },
        )
    };
    app.world_mut().spawn(room(1, "diner", true));
    app.world_mut().spawn(room(2, "diner", false));
    app.world_mut().spawn(room(3, "lounge", true));
    ticks(&mut app, 1);
    let p = profile(&app);
    assert_eq!(p.stats.working_rooms.get("diner"), Some(&1));
    assert_eq!(p.stats.working_rooms.get("lounge"), Some(&1));
    assert_eq!(p.stats.working_rooms.get("shop"), None);
}

#[test]
fn passengers_left_behind_hurt_ship_service() {
    let mut ships = Tally::default();
    let after = Traffic {
        passengers_left_behind: 8,
        ..default()
    };
    rules::tally_traffic(&mut ships, &Traffic::default(), &after);
    assert_eq!(ships.bad, 8.0 * tuning::SHIP_PASSENGER_LEFT_BEHIND);
    assert_eq!(ships.good, 0.0);
}

#[test]
fn appeal_and_staff_count_from_the_world() {
    let mut app = app();
    place(&mut app, "light", 2);
    place(&mut app, "light", 4);
    place(&mut app, "light", 6);
    app.world_mut().spawn(Peon {
        species: "x".into(),
        name: "Mop".into(),
        role: PeonRole::Staff {
            role: StaffRole::Janitor,
        },
    });
    ticks(&mut app, 1);
    let p = profile(&app);
    assert_eq!(p.appeal, 1.75);
    assert_eq!(p.stats.staff, 1);
    assert_eq!(p.stats.objects["light"], 3);
}

// ---------------------------------------------------------------------------
// Data

fn repository_data() -> GameData {
    let root = content::find_assets_root().expect("assets folder");
    content::load_game_data(&root).expect("valid data")
}

#[test]
fn repository_classes_are_sound() {
    let data = repository_data();
    rules::validate(&data).expect("port_classes.ron is valid");
    let names: Vec<&str> = data
        .profile
        .classes
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "Gas Station",
            "Truck Stop",
            "Waystation",
            "Regional Port",
            "Full-Service Spaceport"
        ]
    );
    // Rewards grow class by class.
    for pair in data.profile.classes.windows(2) {
        let (a, b) = (&pair[0].rewards, &pair[1].rewards);
        assert!(b.traffic_tier > a.traffic_tier);
        assert!(b.traffic_multiplier > a.traffic_multiplier);
        assert!(b.grant >= a.grant);
        assert!(!pair[1].objectives.is_empty());
    }
    // The first promotion needs nothing a gas station cannot do: no staff,
    // no research, one pad, and only objects that start unlocked.
    let kit = ["landing_pad", "fuel_pump", "fuel_tank", "drink_cabinet"];
    for objective in &data.profile.classes[1].objectives {
        let ok = match objective {
            Objective::ShipsServed(_) | Objective::CashEarned(_) => true,
            Objective::Reputation(x) => *x <= 50.0,
            Objective::LandingPads(n) => *n <= 1,
            Objective::Installed { object, .. } => kit.contains(&object.as_str()),
            Objective::Appeal(x) => *x <= 3.0,
            _ => false,
        };
        assert!(ok, "{objective:?} is within a gas station's reach");
    }
    let bad = |text: &str| {
        let mut data = repository_data();
        data.profile = ron::from_str(text).unwrap();
        rules::validate(&data)
    };
    assert!(
        bad(
            r#"(classes: [(id: "a", name: "A", rewards: (traffic_tier: 1, traffic_multiplier: 1.0)),
            (id: "b", name: "B", objectives: [Research("customs_desk")],
             rewards: (traffic_tier: 2, traffic_multiplier: 1.0))])"#
        )
        .unwrap_err()
        .contains("cannot be researched")
    );
    assert!(bad(r#"(classes: [])"#).is_err());
    // Working rooms of a type that exists and opens before the class.
    assert!(
        bad(r#"(classes: [(id: "a", name: "A", rewards: (traffic_tier: 1, traffic_multiplier: 1.0)),
            (id: "b", name: "B", objectives: [WorkingRooms(kind: "nope", count: 1)],
             rewards: (traffic_tier: 2, traffic_multiplier: 1.0))])"#)
        .unwrap_err()
        .contains("unknown room type")
    );
    assert!(
        bad(r#"(classes: [(id: "a", name: "A", rewards: (traffic_tier: 1, traffic_multiplier: 1.0)),
            (id: "b", name: "B", objectives: [WorkingRooms(kind: "diner", count: 1)],
             rewards: (traffic_tier: 2, traffic_multiplier: 1.0, unlock_rooms: ["diner"]))])"#)
        .unwrap_err()
        .contains("cannot be designated before it")
    );
    assert!(
        bad(r#"(classes: [(id: "a", name: "A", rewards: (traffic_tier: 1, traffic_multiplier: 1.0)),
            (id: "b", name: "B", objectives: [WorkingRooms(kind: "snack_bar", count: 1)],
             rewards: (traffic_tier: 2, traffic_multiplier: 1.0, unlock_rooms: ["diner"]))])"#)
        .is_ok(),
        "the snack bar is open from the start"
    );
    // The later classes ask for working rooms of the types the class below
    // opened.
    let asks = |class: usize| -> Vec<String> {
        data.profile.classes[class]
            .objectives
            .iter()
            .filter_map(|o| match o {
                Objective::WorkingRooms { kind, .. } => Some(kind.clone()),
                _ => None,
            })
            .collect()
    };
    assert_eq!(asks(2), ["lounge"]);
    assert!(asks(3).contains(&"diner".to_owned()) && asks(3).contains(&"shop".to_owned()));
    assert!(!asks(4).is_empty());
    assert!(
        bad(r#"(classes: [(id: "a", name: "A", rewards: (traffic_tier: 1, traffic_multiplier: 1.0))],
            appeal: {"nope": 1.0})"#)
        .is_err()
    );
}
