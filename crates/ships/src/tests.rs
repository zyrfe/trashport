use super::*;
use nav::NavGrid;
use protocol::build::BuildCommand;
use protocol::coords::{Rotation, TilePos};
use protocol::economy::{Ledger, Wallet};
use protocol::feedback::CommandRejected;
use protocol::grime::Cleanliness;
use protocol::profile::PortProfile;
use protocol::wear::OutOfOrder;

fn def(id: &str, frequency: f32) -> ShipDef {
    ShipDef {
        id: id.into(),
        name: id.into(),
        model: id.into(),
        crew: (2, 2),
        fuel_wanted: (100, 100),
        max_fuel_price: (Money::credits(2), Money::credits(2)),
        frequency,
        callsigns: vec!["TEST".into()],
        passengers: (0, 0),
        layover_minutes: 0,
        min_tier: 1,
    }
}

const BASE: TrafficRates = TrafficRates {
    tier: 1,
    multiplier: 1.0,
    fee_tolerance: 1.0,
    appeal: 0.0,
};

#[test]
fn landing_fees_make_ships_come_less_often() {
    assert_eq!(
        mean_arrival_ticks(Money::ZERO, &BASE),
        tuning::BASE_ARRIVAL_TICKS
    );
    let fee = Money::hundredths((tuning::LANDING_FEE_SCALE * 100.0) as i64);
    assert!(
        (mean_arrival_ticks(fee, &BASE) / tuning::BASE_ARRIVAL_TICKS - std::f64::consts::E).abs()
            < 1e-9
    );
    let mut rng = fastrand::Rng::with_seed(1);
    let mut last = 0.0;
    for credits in [0, 20, 60, 150] {
        let fee = Money::credits(credits);
        let n = 5000;
        let mean = (0..n)
            .map(|_| arrival_interval(fee, &BASE, &mut rng) as f64)
            .sum::<f64>()
            / n as f64;
        let expected = mean_arrival_ticks(fee, &BASE);
        assert!(
            (mean / expected - 1.0).abs() < 0.02,
            "fee {credits}: {mean} vs {expected}"
        );
        assert!(mean > last, "a higher fee means longer gaps");
        last = mean;
        // Every gap stays within the spread.
        for _ in 0..100 {
            let gap = arrival_interval(fee, &BASE, &mut rng) as f64;
            assert!(gap >= expected * (1.0 - tuning::ARRIVAL_SPREAD) - 1.0);
            assert!(gap <= expected * (1.0 + tuning::ARRIVAL_SPREAD) + 1.0);
        }
    }
    // Negative fees are treated as free.
    assert_eq!(
        mean_arrival_ticks(Money::credits(-5), &BASE),
        tuning::BASE_ARRIVAL_TICKS
    );
}

/// The profile's traffic multiplier divides the gap; research's fee
/// tolerance softens the fee. A missing profile is tier 1 at 1.
#[test]
fn traffic_multiplier_and_fee_tolerance_set_the_gap() {
    let fee = Money::credits(30);
    let busy = TrafficRates {
        multiplier: 1.5,
        ..BASE
    };
    assert!((mean_arrival_ticks(fee, &busy) * 1.5 - mean_arrival_ticks(fee, &BASE)).abs() < 1e-9);
    let tolerant = TrafficRates {
        fee_tolerance: 1.3,
        ..BASE
    };
    // The fee's scale is 60 * 1.3.
    assert!(
        (landing_fee_factor(fee, 1.3) - (30.0f64 / (tuning::LANDING_FEE_SCALE * 1.3)).exp()).abs()
            < 1e-12
    );
    assert!(mean_arrival_ticks(fee, &tolerant) < mean_arrival_ticks(fee, &BASE));
    assert_eq!(
        mean_arrival_ticks(Money::ZERO, &tolerant),
        mean_arrival_ticks(Money::ZERO, &BASE),
        "free landing is free either way"
    );
    // From the profile and research.
    assert_eq!(TrafficRates::of(None, None), BASE);
    let profile = PortProfile {
        traffic_tier: 2,
        traffic_multiplier: 1.4,
        ..default()
    };
    let mut modifiers = Modifiers::default();
    modifiers.apply(&protocol::research::Effect::Factor(
        Factor::LandingFeeTolerance,
        1.3,
    ));
    let rates = TrafficRates::of(Some(&profile), Some(&modifiers));
    assert_eq!(rates.tier, 2);
    assert!((rates.multiplier - 1.4).abs() < 1e-6);
    assert!((rates.fee_tolerance - 1.3).abs() < 1e-6);
    // A profile not worked out yet (tier 0, multiplier 0) counts as the start.
    assert_eq!(TrafficRates::of(Some(&PortProfile::default()), None), BASE);
}

#[test]
fn ship_classes_come_by_frequency_and_tier() {
    let mut bus = def("bus", 10.0);
    bus.min_tier = 2;
    let defs = [def("common", 3.0), def("rare", 1.0), def("never", 0.0), bus];
    let mut rng = fastrand::Rng::with_seed(2);
    let mut counts = HashMap::new();
    for _ in 0..8000 {
        *counts
            .entry(pick_ship(&defs, 1, &mut rng).unwrap().id.clone())
            .or_insert(0) += 1;
    }
    let ratio = counts["common"] as f64 / counts["rare"] as f64;
    assert!((ratio - 3.0).abs() < 0.3, "ratio {ratio}");
    assert!(!counts.contains_key("never"));
    assert!(
        !counts.contains_key("bus"),
        "tier 1 never sees a tier-2 class"
    );
    assert!(pick_ship(&[def("never", 0.0)], 1, &mut rng).is_none());
    // At tier 2 the bus comes, by its frequency.
    let buses = (0..1400)
        .filter(|_| pick_ship(&defs, 2, &mut rng).unwrap().id == "bus")
        .count();
    assert!((900..1100).contains(&buses), "{buses} of 1400 at 10 in 14");
    // Only tier-2 classes and a tier-1 port: nobody comes.
    assert!(pick_ship(&defs[3..], 1, &mut rng).is_none());
}

#[test]
fn the_real_classes_have_tiers() {
    let root = content::find_assets_root().unwrap();
    let data = content::load_game_data(&root).unwrap();
    let bus = data.ship("star_bus").expect("a passenger ship");
    assert_eq!(bus.model, "star_bus");
    assert_eq!(bus.min_tier, 2);
    assert!(bus.passengers.0 >= 10 && bus.passengers.1 >= bus.passengers.0);
    assert!(
        bus.layover_ticks() > tuning::MAX_STAY_TICKS / 2,
        "a long layover"
    );
    for def in data.ships.iter().filter(|d| d.id != "star_bus") {
        assert_eq!(def.min_tier, 1, "{} comes to a gas station", def.id);
        assert_eq!(def.passengers, (0, 0));
    }
    let mut rng = fastrand::Rng::with_seed(9);
    for _ in 0..500 {
        assert_ne!(pick_ship(&data.ships, 1, &mut rng).unwrap().id, "star_bus");
    }
    assert!((0..500).any(|_| pick_ship(&data.ships, 2, &mut rng).unwrap().id == "star_bus"));
}

#[test]
fn fuel_flow_follows_research_carrying_fractions() {
    assert_eq!(pump_litres(1.0, 0.0), (tuning::FUEL_LITRES_PER_TICK, 0.0));
    // 1.25 pumps 5 a tick; 1.1 pumps 4.4: four ticks of 4 and one of 6 in 5.
    let mut carry = 0.0;
    let mut total = 0;
    for _ in 0..100 {
        let (litres, left) = pump_litres(1.1, carry);
        carry = left;
        total += litres;
    }
    assert!((439..=440).contains(&total), "{total}");
    assert_eq!(pump_litres(1.25, 0.0).0, 5);
}

#[test]
fn pads_are_reserved_one_ship_each() {
    let mut world = World::new();
    let a = world.spawn_empty().id();
    let b = world.spawn_empty().id();
    let ship = world.spawn_empty().id();
    let mut bookings = PadBookings::default();
    assert_eq!(free_pad(&[a, b], &bookings), Some(a));
    bookings.0.insert(a, ship);
    assert_eq!(free_pad(&[a, b], &bookings), Some(b));
    bookings.0.insert(b, ship);
    assert_eq!(free_pad(&[a, b], &bookings), None);
}

fn docked(crew_ashore: u8, crew_aboard: u8, fuelling: bool, recalled: bool) -> (Ship, Visit) {
    let mut world = World::new();
    let pad = world.spawn_empty().id();
    let mut ship = Ship {
        def: "x".into(),
        callsign: "X-1".into(),
        phase: ShipPhase::Landing,
        phase_started: 0,
        phase_ends: 0,
        pad,
        berth: Vec3::ZERO,
        yaw: 0.0,
        fuel_wanted: 100,
        fuel_loaded: 0,
        crew_total: 3,
        crew_ashore,
        passengers_total: 0,
        passengers_ashore: 0,
        mood: ShipMood::Arriving,
        recalled,
        fee_paid: Money::ZERO,
    };
    let mut visit = Visit {
        fuel_limit: Money::credits(2),
        crew_aboard,
        next_crew: 0,
        passengers_aboard: 0,
        next_passengers: 0,
        docked_at: 0,
        recall_at: 0,
        leave_by: 0,
        fuelling: false,
        ramp: Pose::default(),
        pump_broken_since: None,
        layover: 0,
        layover_until: 0,
        fuel_carry: 0.0,
        fuelled_at: None,
        serial: 0,
    };
    dock(&mut ship, &mut visit, 1000, Money::credits(5));
    visit.fuelling = fuelling;
    (ship, visit)
}

#[test]
fn departure_waits_for_fuel_and_crew_then_recalls_then_leaves_regardless() {
    let start = 1000;
    let recall = start + tuning::MAX_STAY_TICKS;
    let hard = recall + tuning::RECALL_GRACE_TICKS;
    let (ship, visit) = docked(0, 3, true, false);
    assert_eq!(ship.phase, ShipPhase::Docked);
    assert_eq!(ship.phase_ends, hard, "phase_ends is the latest departure");
    assert_eq!((visit.recall_at, visit.leave_by), (recall, hard));
    assert_eq!(ship.fee_paid, Money::credits(5));
    assert_eq!(ship.mood, ShipMood::Fuelling);

    // Fuelling or crew still out or still to come ashore: stay.
    assert_eq!(dock_action(start + 1, &ship, &visit), DockAction::Stay);
    let (ship, visit) = docked(2, 0, false, false);
    assert_eq!(dock_action(start + 1, &ship, &visit), DockAction::Stay);
    let (ship, visit) = docked(0, 1, false, false);
    assert_eq!(dock_action(start + 1, &ship, &visit), DockAction::Stay);
    // Fuel done and everyone aboard: leave.
    let (ship, visit) = docked(0, 0, false, false);
    assert_eq!(dock_action(start + 1, &ship, &visit), DockAction::Depart);
    // The longest stay: recall, once.
    let (ship, visit) = docked(2, 0, false, false);
    assert_eq!(dock_action(recall, &ship, &visit), DockAction::Recall);
    let (ship, visit) = docked(2, 0, false, true);
    assert_eq!(dock_action(recall + 1, &ship, &visit), DockAction::Stay);
    // The hard limit: leave regardless of crew and fuel.
    let (ship, visit) = docked(2, 1, true, true);
    assert_eq!(dock_action(hard, &ship, &visit), DockAction::Depart);
}

/// A ship with a layover sends its passengers ashore, stays at least the
/// layover, recalls everyone when it ends, and leaves regardless after the
/// grace period, like crew.
#[test]
fn layovers_hold_the_ship_for_its_passengers() {
    let start = 1000;
    let (mut ship, mut visit) = docked(0, 0, false, false);
    ship.passengers_total = 15;
    visit.passengers_aboard = 15;
    visit.layover = 600;
    dock(&mut ship, &mut visit, start, Money::ZERO);
    visit.fuelling = false;
    assert_eq!(
        dock_action(start + 1, &ship, &visit),
        DockAction::Stay,
        "still to come ashore"
    );
    visit.passengers_aboard = 0;
    ship.passengers_ashore = 15;
    assert_eq!(visit.layover_until, start + 600);
    assert_eq!(visit.recall_at, start + 600, "called back when it ends");
    assert_eq!(visit.leave_by, start + 600 + tuning::RECALL_GRACE_TICKS);
    assert_eq!(dock_action(start + 1, &ship, &visit), DockAction::Stay);
    // Everyone back early: still waits out the layover.
    ship.passengers_ashore = 0;
    assert_eq!(dock_action(start + 300, &ship, &visit), DockAction::Stay);
    ship.passengers_ashore = 3;
    assert_eq!(dock_action(start + 600, &ship, &visit), DockAction::Recall);
    ship.recalled = true;
    assert_eq!(
        dock_action(start + 601, &ship, &visit),
        DockAction::Stay,
        "waits for the last three"
    );
    ship.passengers_ashore = 0;
    assert_eq!(dock_action(start + 601, &ship, &visit), DockAction::Depart);
    ship.passengers_ashore = 3;
    assert_eq!(
        dock_action(visit.leave_by, &ship, &visit),
        DockAction::Depart,
        "the hard limit"
    );
}

#[test]
fn captains_fuel_limit_follows_price_tolerance() {
    let mut world = World::new();
    let pad = world.spawn_empty().id();
    let placed = PlacedObject {
        def: "landing_pad".into(),
        origin: TilePos::new(0, 0, 0),
        rotation: Rotation::default(),
        size: protocol::defs::Footprint::new(12, 12),
        layer: protocol::defs::ObjectLayer::Ground,
        owner: None,
    };
    let metas = ModelMetas::default();
    let def = def("x", 1.0);
    let mut tolerant = Modifiers::default();
    tolerant.apply(&protocol::research::Effect::Factor(
        Factor::PriceTolerance,
        1.1,
    ));
    let limit = |modifiers: Option<&Modifiers>| {
        let mut rng = fastrand::Rng::with_seed(4);
        new_ship(&def, pad, &placed, &metas, 0, &mut rng, modifiers)
            .1
            .fuel_limit
    };
    assert_eq!(limit(None), Money::credits(2));
    assert_eq!(limit(Some(&tolerant)), Money::hundredths(220));
}

#[test]
fn fuelling_outcomes_set_the_mood() {
    let (mut ship, mut visit) = docked(0, 0, true, false);
    stop_fuelling(&mut ship, &mut visit, FuelStop::TooExpensive);
    assert_eq!(ship.mood, ShipMood::FuelTooExpensive);
    assert!(!visit.fuelling);
    let (mut ship, mut visit) = docked(0, 0, true, false);
    stop_fuelling(&mut ship, &mut visit, FuelStop::NoPump);
    assert_eq!(ship.mood, ShipMood::NoFuel);
    let (mut ship, mut visit) = docked(0, 0, true, false);
    ship.fuel_loaded = 10;
    stop_fuelling(&mut ship, &mut visit, FuelStop::NoFuel);
    assert_eq!(ship.mood, ShipMood::ShortOfFuel);
}

// ---------------------------------------------------------------------------
// With an app, the repository's data and no peons: crew who come ashore
// never come back unless the test says so.

#[derive(Resource, Default)]
struct Seen {
    crew: Vec<Entity>,
    /// Groups of passengers sent ashore: ship, count, when to start back.
    passengers: Vec<(Entity, u8, u64)>,
    recalls: Vec<Entity>,
    leaving: Vec<Entity>,
}

fn test_app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        content::ContentPlugin::default(),
        net::NetPlugin::default(),
        clock::ClockPlugin,
        grid::GridPlugin::default(),
        build::BuildPlugin,
        nav::NavPlugin,
        economy::EconomyPlugin,
        ShipsPlugin,
    ));
    app.init_resource::<Seen>()
        .add_observer(|spawn: On<SpawnCrew>, mut seen: ResMut<Seen>| seen.crew.push(spawn.ship))
        .add_observer(|spawn: On<SpawnPassengers>, mut seen: ResMut<Seen>| {
            seen.passengers.push((spawn.ship, spawn.count, spawn.until))
        })
        .add_observer(|recall: On<RecallCrew>, mut seen: ResMut<Seen>| {
            seen.recalls.push(recall.ship)
        })
        .add_observer(|leaving: On<ShipLeaving>, mut seen: ResMut<Seen>| {
            seen.leaving.push(leaving.ship)
        });
    app.finish();
    app.cleanup();
    app.update();
    app
}

fn send(app: &mut App, message: BuildCommand) {
    app.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message,
    });
    app.update();
}

fn place(app: &mut App, def: &str, x: i32, z: i32) {
    send(
        app,
        BuildCommand::PlaceObject {
            def: def.into(),
            origin: TilePos::new(x, z, 0),
            rotation: Rotation::default(),
        },
    );
}

fn tick(app: &mut App) {
    app.world_mut().run_schedule(FixedUpdate);
}

fn now(app: &App) -> u64 {
    app.world().resource::<GameClock>().tick
}

fn ship(app: &mut App) -> Option<(Entity, Ship)> {
    let mut ships = app.world_mut().query::<(Entity, &Ship)>();
    ships.iter(app.world()).next().map(|(e, s)| (e, s.clone()))
}

fn run_until(app: &mut App, limit: u64, what: &str, mut done: impl FnMut(&mut App) -> bool) {
    for _ in 0..limit {
        tick(app);
        if done(app) {
            return;
        }
    }
    panic!("timed out waiting for {what}");
}

/// A pad at (10, 10), a pump by its fuel socket, a tank, all stocked.
fn truck_stop(app: &mut App) {
    place(app, "landing_pad", 10, 10);
    // The pad's fuel socket is at about (21.6, 13.6); this pump's centre is
    // (22.5, 13.5).
    place(app, "fuel_pump", 22, 13);
    place(app, "fuel_tank", 30, 30);
    assert_eq!(app.world().resource::<ObjectIndex>().len(), 3);
}

fn set_fuel_price(app: &mut App, price: Money) {
    app.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message: protocol::economy::EconomyCommand::SetPrice {
            object: TilePos::new(30, 30, 0),
            slot: 0,
            price,
        },
    });
    app.update();
}

#[test]
fn a_visit_runs_through_every_phase() {
    let mut app = test_app();
    truck_stop(&mut app);
    // Cheap enough for every captain.
    set_fuel_price(&mut app, Money::credits(1));
    let pad = landing_pads(
        app.world().resource::<ObjectIndex>(),
        app.world().resource::<GameData>(),
    )[0];
    run_until(&mut app, 400, "a ship", |app| ship(app).is_some());
    let (entity, inbound) = ship(&mut app).unwrap();
    assert_eq!(inbound.phase, ShipPhase::Inbound);
    assert_eq!(inbound.pad, pad);
    assert!(app.world().resource::<PadBookings>().is_booked(pad));
    // The berth is the pad's `ship` socket: the pad centre, raised.
    assert!((inbound.berth - Vec3::new(16.0, 0.15, 16.0)).length() < 1e-3);
    assert_eq!(
        inbound.phase_ends - inbound.phase_started,
        tuning::INBOUND_TICKS
    );

    // The pad cannot be bulldozed while the ship holds it.
    // Offline, rejections addressed to the server arrive as local messages.
    app.world_mut()
        .resource_mut::<Messages<CommandRejected>>()
        .clear();
    send(
        &mut app,
        BuildCommand::RemoveObject {
            tile: TilePos::new(12, 12, 0),
        },
    );
    assert!(app.world().resource::<ObjectIndex>().get(pad).is_some());
    let reasons: Vec<String> = app
        .world_mut()
        .resource_mut::<Messages<CommandRejected>>()
        .drain()
        .map(|m| m.reason)
        .collect();
    assert_eq!(reasons, ["A ship is using this landing pad"]);

    run_until(&mut app, 100, "landing", |app| {
        ship(app).unwrap().1.phase == ShipPhase::Landing
    });
    let wallet_before = app.world().resource::<Wallet>().balance;
    run_until(&mut app, 100, "docking", |app| {
        ship(app).unwrap().1.phase == ShipPhase::Docked
    });
    let docked = ship(&mut app).unwrap().1;
    let fee = app.world().resource::<PortSettings>().landing_fee;
    assert_eq!(docked.fee_paid, fee);
    assert_eq!(
        app.world().resource::<Wallet>().balance - wallet_before,
        fee
    );
    assert_eq!(app.world().resource::<Ledger>().all_time.landing_fees, fee);
    assert_eq!(app.world().resource::<Traffic>().landed, 1);
    assert_eq!(docked.mood, ShipMood::Fuelling);

    // Crew come ashore one after another.
    run_until(&mut app, 200, "all crew ashore", |app| {
        let ship = ship(app).unwrap().1;
        ship.crew_ashore == ship.crew_total
    });
    assert_eq!(
        app.world().resource::<Seen>().crew.len(),
        docked.crew_total as usize
    );
    // Fuel flows until the captain has what he wanted.
    run_until(&mut app, 400, "fuelling", |app| {
        ship(app).unwrap().1.mood != ShipMood::Fuelling
    });
    let fuelled = ship(&mut app).unwrap().1;
    assert_eq!(fuelled.mood, ShipMood::Served);
    assert_eq!(fuelled.fuel_loaded, fuelled.fuel_wanted);
    assert_eq!(fuelled.phase, ShipPhase::Docked, "waits for its crew");
    let litres = app.world().resource::<Traffic>().litres_sold;
    assert_eq!(litres, fuelled.fuel_wanted as u64);
    let sold = app
        .world()
        .resource::<Ledger>()
        .all_time
        .good("hyperdiesel")
        .map(|g| g.units_sold);
    assert_eq!(sold, Some(fuelled.fuel_wanted));

    // The crew come back aboard; the ship leaves at once.
    for _ in 0..fuelled.crew_total {
        app.world_mut().trigger(CrewBoarded {
            ship: entity,
            peon: Entity::PLACEHOLDER,
        });
    }
    tick(&mut app);
    let leaving = ship(&mut app).unwrap().1;
    assert_eq!(leaving.phase, ShipPhase::Departing);
    assert_eq!(leaving.crew_ashore, 0);
    assert!(app.world().resource::<Seen>().recalls.is_empty());
    run_until(&mut app, 100, "the ship to go", |app| ship(app).is_none());
    let traffic = app.world().resource::<Traffic>().clone();
    assert_eq!(
        (
            traffic.departed,
            traffic.refuelled,
            traffic.crew_left_behind
        ),
        (1, 1, 0)
    );
    assert!(!app.world().resource::<PadBookings>().is_booked(pad));
}

#[test]
fn crew_who_stay_out_are_recalled_then_left_behind() {
    let mut app = test_app();
    truck_stop(&mut app);
    run_until(&mut app, 600, "docking", |app| {
        ship(app).is_some_and(|(_, s)| s.phase == ShipPhase::Docked)
    });
    let docked_at = now(&app);
    let (entity, docked) = ship(&mut app).unwrap();
    run_until(&mut app, tuning::MAX_STAY_TICKS + 1, "the recall", |app| {
        ship(app).unwrap().1.recalled
    });
    // A refuelling stop calls its crew back an hour after it is fuelled, or
    // at the longest stay if that comes first.
    let fuelled_at = app
        .world()
        .get::<Visit>(entity)
        .unwrap()
        .fuelled_at
        .unwrap();
    let recall_at =
        (docked_at + tuning::MAX_STAY_TICKS).min(fuelled_at + tuning::FUELLED_RECALL_TICKS);
    assert_eq!(now(&app), recall_at);
    assert_eq!(app.world().resource::<Seen>().recalls, [entity]);
    // Calling them back after fuelling is routine; only the longest stay
    // counts as a recall.
    let dawdled = recall_at == docked_at + tuning::MAX_STAY_TICKS;
    assert_eq!(app.world().resource::<Traffic>().recalled, dawdled as u32);
    // One crew member makes it back; the rest dawdle past the grace period.
    app.world_mut().trigger(CrewBoarded {
        ship: entity,
        peon: Entity::PLACEHOLDER,
    });
    run_until(
        &mut app,
        tuning::RECALL_GRACE_TICKS + 1,
        "the departure",
        |app| ship(app).unwrap().1.phase == ShipPhase::Departing,
    );
    assert_eq!(now(&app), recall_at + tuning::RECALL_GRACE_TICKS);
    assert_eq!(app.world().resource::<Seen>().leaving, [entity]);
    assert_eq!(
        app.world().resource::<Traffic>().crew_left_behind,
        docked.crew_total as u32 - 1
    );
    run_until(&mut app, 100, "the ship to go", |app| ship(app).is_none());
}

#[test]
fn no_pump_no_fuel_and_prices_above_the_limit() {
    // A pad with no pump in reach.
    let mut app = test_app();
    place(&mut app, "landing_pad", 10, 10);
    place(&mut app, "fuel_pump", 40, 40);
    place(&mut app, "fuel_tank", 30, 30);
    run_until(&mut app, 600, "docking", |app| {
        ship(app).is_some_and(|(_, s)| s.phase == ShipPhase::Docked)
    });
    tick(&mut app);
    assert_eq!(ship(&mut app).unwrap().1.mood, ShipMood::NoFuel);

    // A pump in reach but fuel dearer than any captain pays.
    let mut app = test_app();
    truck_stop(&mut app);
    set_fuel_price(&mut app, Money::credits(50));
    run_until(&mut app, 600, "docking", |app| {
        ship(app).is_some_and(|(_, s)| s.phase == ShipPhase::Docked)
    });
    tick(&mut app);
    let refused = ship(&mut app).unwrap().1;
    assert_eq!(refused.mood, ShipMood::FuelTooExpensive);
    assert_eq!(refused.fuel_loaded, 0);
    let fuel = app
        .world()
        .resource::<Ledger>()
        .all_time
        .good("hyperdiesel")
        .cloned()
        .unwrap();
    assert_eq!((fuel.units_sold, fuel.refused), (0, 1));
}

#[test]
fn ships_only_come_while_a_pad_is_free() {
    let mut app = test_app();
    for _ in 0..500 {
        tick(&mut app);
    }
    assert!(ship(&mut app).is_none(), "no pad, no ships");
    assert_eq!(app.world().resource::<Traffic>().next_arrival, None);
    place(&mut app, "landing_pad", 10, 10);
    run_until(&mut app, 400, "a ship", |app| ship(app).is_some());
    // A long layover, so it holds the pad for longer than anyone circles.
    let (first, _) = ship(&mut app).unwrap();
    app.world_mut().get_mut::<Visit>(first).unwrap().layover = 10_000;
    // With the only pad held, the next arrival circles, and while it does no
    // other ship is due.
    run_until(&mut app, 2000, "a ship circling", |app| {
        app.world().resource::<Traffic>().circling > 0
    });
    let traffic = app.world().resource::<Traffic>().clone();
    assert_eq!((traffic.circling, traffic.turned_away), (1, 0));
    assert_eq!(traffic.next_arrival, None, "the next arrival is held back");
    // The docked ship's crew never come back (no peons here), so the pad
    // stays taken and the circling ship gives up after its hold.
    let since = app.world().resource::<Holding>().0.clone().unwrap().since;
    run_until(
        &mut app,
        tuning::HOLD_TICKS + 1,
        "the circling ship to give up",
        |app| app.world().resource::<Traffic>().turned_away > 0,
    );
    assert_eq!(now(&app) - since, tuning::HOLD_TICKS);
    let traffic = app.world().resource::<Traffic>().clone();
    assert_eq!(
        (traffic.circling, traffic.turned_away, traffic.held),
        (0, 1, 0)
    );
    assert!(traffic.next_arrival.is_some(), "arrivals roll again");
    let mut ships = app.world_mut().query::<&Ship>();
    assert_eq!(ships.iter(app.world()).count(), 1);
}

/// A ship that circles lands as soon as the pad comes free.
#[test]
fn a_busy_pad_holds_the_next_arrival_back() {
    let mut app = test_app();
    // A pad and nothing else: no fuel, so ships leave once their crew are
    // back aboard.
    place(&mut app, "landing_pad", 10, 10);
    run_until(&mut app, 600, "docking", |app| {
        ship(app).is_some_and(|(_, s)| s.phase == ShipPhase::Docked)
    });
    let (first, docked) = ship(&mut app).unwrap();
    run_until(&mut app, 2000, "a ship circling", |app| {
        app.world().resource::<Traffic>().circling > 0
    });
    let circling_since = app.world().resource::<Holding>().0.clone().unwrap().since;
    // The crew come back: the first ship leaves and the circling one lands.
    for _ in 0..docked.crew_total {
        app.world_mut().trigger(CrewBoarded {
            ship: first,
            peon: Entity::PLACEHOLDER,
        });
    }
    run_until(
        &mut app,
        tuning::HOLD_TICKS,
        "the circling ship to come in",
        |app| app.world().resource::<Traffic>().held > 0,
    );
    assert!(now(&app) - circling_since < tuning::HOLD_TICKS);
    let traffic = app.world().resource::<Traffic>().clone();
    assert_eq!(
        (traffic.circling, traffic.turned_away, traffic.held),
        (0, 0, 1)
    );
    let mut ships = app.world_mut().query::<(Entity, &Ship)>();
    let second: Vec<_> = ships
        .iter(app.world())
        .filter(|(e, _)| *e != first)
        .map(|(_, s)| s.phase)
        .collect();
    assert_eq!(second, [ShipPhase::Inbound]);
}

/// Ships wanting to land over `ticks`, with a cleanliness rating and a
/// profile in the world if given.
fn arrivals(rating: Option<u8>, profile: Option<PortProfile>, ticks: u64) -> u32 {
    let mut app = test_app();
    if let Some(rating) = rating {
        app.world_mut().spawn(Cleanliness {
            rating,
            ..default()
        });
    }
    if let Some(profile) = profile {
        app.world_mut().spawn(profile);
    }
    // Crew go straight back aboard, so ships leave as soon as they can.
    app.add_observer(|spawn: On<SpawnCrew>, mut commands: Commands| {
        commands.trigger(CrewBoarded {
            ship: spawn.ship,
            peon: Entity::PLACEHOLDER,
        });
    });
    // Pads enough that none is ever busy: arrivals alone.
    for (x, z) in [(10, 10), (30, 10), (50, 10), (10, 30), (30, 30), (50, 30)] {
        place(&mut app, "landing_pad", x, z);
    }
    for _ in 0..ticks {
        tick(&mut app);
    }
    let traffic = app.world().resource::<Traffic>();
    traffic.landed
        + traffic.turned_away
        + traffic.circling
        + (ship(&mut app).is_some_and(|(_, s)| s.phase != ShipPhase::Docked) as u32)
}

/// Cleanliness reaches arrivals through reputation in the profile's
/// multiplier, and only there.
#[test]
fn arrivals_follow_the_profile_not_cleanliness_directly() {
    let ticks = 6000;
    let none = arrivals(None, None, ticks);
    let filthy = arrivals(Some(0), None, ticks);
    assert_eq!(none, filthy, "no direct cleanliness factor");
    let doubled = arrivals(
        None,
        Some(PortProfile {
            traffic_tier: 1,
            traffic_multiplier: 2.0,
            ..default()
        }),
        ticks,
    );
    let ratio = doubled as f32 / none.max(1) as f32;
    assert!((1.6..2.4).contains(&ratio), "{none} at 1x, {doubled} at 2x");
}

#[test]
fn docked_hulls_keep_walkers_off_and_open_up_on_departure() {
    let mut app = test_app();
    truck_stop(&mut app);
    set_fuel_price(&mut app, Money::credits(1));
    run_until(&mut app, 600, "docking", |app| {
        ship(app).is_some_and(|(_, s)| s.phase == ShipPhase::Docked)
    });
    let (entity, docked) = ship(&mut app).unwrap();
    let def = app
        .world()
        .resource::<GameData>()
        .ship(&docked.def)
        .unwrap()
        .clone();
    let meta = app
        .world()
        .resource::<ModelMetas>()
        .ship(&def)
        .unwrap()
        .clone();
    let tiles = app
        .world()
        .resource::<NavBlockers>()
        .get(entity)
        .expect("hull tiles set")
        .to_vec();
    let visit = app.world().get::<Visit>(entity).unwrap().clone();
    let ramp = TilePos::from_world(visit.ramp.pos, 0);
    assert!(!tiles.contains(&ramp), "the ramp tile stays free");
    // Roughly the hull's footprint.
    let size = meta.bounds.size();
    let area = (size.x * size.z) as usize;
    assert!(
        tiles.len() > area / 2 && tiles.len() <= area,
        "{} tiles",
        tiles.len()
    );
    // The hull's middle is under the berth.
    let middle = TilePos::from_world(docked.berth, 0);
    assert!(tiles.contains(&middle));
    app.update();
    let nav = app.world().resource::<NavGrid>();
    assert!(!nav.is_walkable(middle), "nobody walks through the hull");
    assert!(nav.is_walkable(ramp));
    // A tile on the pad well clear of the hull is still open.
    assert!(nav.is_walkable(TilePos::new(10, 10, 0)));

    // Fuelled and everyone back aboard: the ship leaves and the tiles open
    // again.
    run_until(&mut app, 600, "fuelled with all crew ashore", |app| {
        let ship = ship(app).unwrap().1;
        ship.crew_ashore == ship.crew_total && ship.mood != ShipMood::Fuelling
    });
    for _ in 0..docked.crew_total {
        app.world_mut().trigger(CrewBoarded {
            ship: entity,
            peon: Entity::PLACEHOLDER,
        });
    }
    run_until(&mut app, 400, "departing", |app| {
        ship(app).is_some_and(|(_, s)| s.phase == ShipPhase::Departing)
    });
    assert!(app.world().resource::<NavBlockers>().get(entity).is_none());
    app.update();
    assert!(app.world().resource::<NavGrid>().is_walkable(middle));
}

#[test]
fn hull_tiles_follow_the_ship_round() {
    let bounds = protocol::model::ModelBounds {
        min: [-1.0, 0.0, -3.0],
        max: [1.0, 2.0, 3.0],
    };
    let along_z = hull_tiles(&bounds, Pose::new(Vec3::new(10.0, 0.0, 10.0), 0.0), None);
    let along_x = hull_tiles(
        &bounds,
        Pose::new(Vec3::new(10.0, 0.0, 10.0), std::f32::consts::FRAC_PI_2),
        None,
    );
    assert_eq!(along_z.len(), 12);
    assert_eq!(along_x.len(), 12);
    assert!(
        along_z
            .iter()
            .all(|t| (9..=10).contains(&t.x) && (7..=12).contains(&t.z))
    );
    assert!(
        along_x
            .iter()
            .all(|t| (7..=12).contains(&t.x) && (9..=10).contains(&t.z))
    );
    let ramp = Vec3::new(10.5, 0.0, 12.5);
    let with_ramp = hull_tiles(
        &bounds,
        Pose::new(Vec3::new(10.0, 0.0, 10.0), 0.0),
        Some(ramp),
    );
    assert_eq!(with_ramp.len(), 11);
    assert!(!with_ramp.contains(&TilePos::new(10, 12, 0)));
}

#[test]
fn broken_pumps_do_not_fuel_ships() {
    let mut app = test_app();
    truck_stop(&mut app);
    set_fuel_price(&mut app, Money::credits(1));
    let pump = app
        .world()
        .resource::<ObjectIndex>()
        .top_at(TilePos::new(22, 13, 0))
        .unwrap();
    app.world_mut().entity_mut(pump).insert(OutOfOrder);
    run_until(&mut app, 600, "docking", |app| {
        ship(app).is_some_and(|(_, s)| s.phase == ShipPhase::Docked)
    });
    for _ in 0..50 {
        tick(&mut app);
    }
    let waiting = ship(&mut app).unwrap().1;
    assert_eq!(waiting.fuel_loaded, 0, "nothing from a broken pump");
    assert_eq!(
        waiting.mood,
        ShipMood::Fuelling,
        "still hoping for a repair"
    );
    // Repaired in time: fuel flows, and every sale names the pump.
    app.world_mut().entity_mut(pump).remove::<OutOfOrder>();
    app.world_mut()
        .resource_mut::<Messages<protocol::economy::Sold>>()
        .clear();
    run_until(&mut app, 400, "fuelled", |app| {
        ship(app).unwrap().1.mood == ShipMood::Served
    });
    let sold: Vec<protocol::economy::Sold> = app
        .world_mut()
        .resource_mut::<Messages<protocol::economy::Sold>>()
        .drain()
        .collect();
    assert!(!sold.is_empty());
    assert!(sold.iter().all(|s| s.object == pump
        && s.buyer.is_none()
        && s.good == "hyperdiesel"
        && s.at == TilePos::new(22, 13, 0)));
    let litres: u32 = sold.iter().map(|s| s.units).sum();
    assert_eq!(litres, ship(&mut app).unwrap().1.fuel_loaded);

    // Never repaired: the captain gives up on fuel.
    let mut app = test_app();
    truck_stop(&mut app);
    set_fuel_price(&mut app, Money::credits(1));
    let pump = app
        .world()
        .resource::<ObjectIndex>()
        .top_at(TilePos::new(22, 13, 0))
        .unwrap();
    app.world_mut().entity_mut(pump).insert(OutOfOrder);
    run_until(&mut app, 600, "docking", |app| {
        ship(app).is_some_and(|(_, s)| s.phase == ShipPhase::Docked)
    });
    run_until(
        &mut app,
        tuning::BROKEN_PUMP_PATIENCE_TICKS + 5,
        "giving up",
        |app| ship(app).unwrap().1.mood != ShipMood::Fuelling,
    );
    let gave_up = ship(&mut app).unwrap().1;
    assert_eq!((gave_up.mood, gave_up.fuel_loaded), (ShipMood::NoFuel, 0));
}

/// A test port at traffic tier 2 that only sees star buses.
fn bus_station() -> App {
    let mut app = test_app();
    app.world_mut()
        .resource_mut::<GameData>()
        .ships
        .retain(|def| def.id == "star_bus");
    app.world_mut().spawn(PortProfile {
        traffic_tier: 2,
        traffic_multiplier: 1.0,
        ..default()
    });
    place(&mut app, "landing_pad", 10, 10);
    run_until(&mut app, 600, "a bus to dock", |app| {
        ship(app).is_some_and(|(_, s)| s.phase == ShipPhase::Docked)
    });
    app
}

#[test]
fn passengers_go_ashore_and_the_ship_waits_out_its_layover() {
    let mut app = bus_station();
    let docked_at = now(&app);
    let (entity, bus) = ship(&mut app).unwrap();
    assert_eq!(bus.def, "star_bus");
    assert!(bus.passengers_total >= 12, "{}", bus.passengers_total);
    let layover = app
        .world()
        .resource::<GameData>()
        .ship("star_bus")
        .unwrap()
        .layover_ticks();
    // Crew come down, then passengers in small groups, told when to start
    // back so they are aboard as the layover ends.
    run_until(&mut app, 600, "everyone ashore", |app| {
        let s = ship(app).unwrap().1;
        s.crew_ashore == s.crew_total && s.passengers_ashore == s.passengers_total
    });
    let groups = app.world().resource::<Seen>().passengers.clone();
    assert!(groups.len() >= 3, "{groups:?}");
    assert!(groups.iter().all(|&(ship, count, until)| ship == entity
        && (1..=tuning::PASSENGER_GROUP_MAX).contains(&count)
        && until == docked_at + layover - tuning::PASSENGER_RETURN_TICKS));
    let landed: u32 = groups.iter().map(|g| g.1 as u32).sum();
    assert_eq!(landed, bus.passengers_total as u32);
    assert_eq!(app.world().resource::<Traffic>().passengers, landed);
    for _ in 0..bus.crew_total {
        app.world_mut().trigger(CrewBoarded {
            ship: entity,
            peon: Entity::PLACEHOLDER,
        });
    }
    // Passengers ashore keep it here, and the layover ends with a recall.
    run_until(&mut app, layover + 1, "the end of the layover", |app| {
        ship(app).unwrap().1.recalled
    });
    assert_eq!(now(&app) - docked_at, layover);
    assert_eq!(app.world().resource::<Seen>().recalls, [entity]);
    assert_eq!(ship(&mut app).unwrap().1.phase, ShipPhase::Docked);
    // The peons crate reports each one back aboard.
    for left in (0..bus.passengers_total).rev() {
        app.world_mut().trigger(PassengerBoarded {
            ship: entity,
            peon: Entity::PLACEHOLDER,
        });
        tick(&mut app);
        let s = ship(&mut app).unwrap().1;
        assert_eq!(s.passengers_ashore, left);
        if left > 0 {
            assert_eq!(s.phase, ShipPhase::Docked, "{left} still ashore");
        } else {
            assert_eq!(s.phase, ShipPhase::Departing, "everyone aboard");
        }
    }
    let traffic = app.world().resource::<Traffic>();
    assert_eq!(
        (traffic.passengers_left_behind, traffic.crew_left_behind),
        (0, 0)
    );
    assert!(app.world().resource::<Seen>().leaving.is_empty());
}

#[test]
fn passengers_who_stay_out_are_left_behind_at_the_hard_limit() {
    let mut app = bus_station();
    let docked_at = now(&app);
    let (entity, bus) = ship(&mut app).unwrap();
    run_until(&mut app, 600, "everyone ashore", |app| {
        let s = ship(app).unwrap().1;
        s.crew_ashore == s.crew_total && s.passengers_ashore == s.passengers_total
    });
    for _ in 0..bus.crew_total {
        app.world_mut().trigger(CrewBoarded {
            ship: entity,
            peon: Entity::PLACEHOLDER,
        });
    }
    let layover = app
        .world()
        .resource::<GameData>()
        .ship("star_bus")
        .unwrap()
        .layover_ticks();
    run_until(
        &mut app,
        layover + tuning::RECALL_GRACE_TICKS + 1,
        "the departure",
        |app| ship(app).unwrap().1.phase == ShipPhase::Departing,
    );
    assert_eq!(now(&app) - docked_at, layover + tuning::RECALL_GRACE_TICKS);
    assert_eq!(app.world().resource::<Seen>().leaving, [entity]);
    let traffic = app.world().resource::<Traffic>();
    assert_eq!(traffic.passengers_left_behind, bus.passengers_total as u32);
    assert_eq!(ship(&mut app).unwrap().1.passengers_ashore, 0);
}

/// An appealing port draws more passenger ships: at appeal 20 their share
/// of arrivals is about twice what it is with none, and other classes are
/// as often as ever relative to each other.
#[test]
fn appeal_draws_passenger_ships() {
    let defs = vec![def("tug", 3.0), {
        let mut bus = def("bus", 1.0);
        bus.passengers = (10, 20);
        bus
    }];
    let share = |appeal: f64| {
        let rates = TrafficRates { appeal, ..BASE };
        let mut rng = fastrand::Rng::with_seed(3);
        let buses = (0..4000)
            .filter(|_| pick_ship_for(&defs, &rates, &mut rng).unwrap().id == "bus")
            .count();
        buses as f64 / 4000.0
    };
    let plain = share(0.0);
    let appealing = share(20.0);
    assert!((plain - 0.25).abs() < 0.03, "{plain}");
    // 2 / (3 + 2) at a draw of 2.
    assert!((appealing - 0.4).abs() < 0.03, "{appealing}");
    assert_eq!(passenger_draw(0.0), 1.0);
    assert!((passenger_draw(20.0) - 2.0).abs() < 1e-9);
}
