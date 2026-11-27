//! The road from gas station to spaceport, end to end on the real data:
//! research locks on a truck stop built through real commands, how fast a
//! port climbs the first classes, how many points funding buys, and a
//! joined client watching it all replicate and driving research.
//!
//! Run with `--nocapture` to see the pacing numbers.

use std::net::{Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use bevy::ecs::message::Messages;
use bevy::prelude::*;
use bevy_replicon::prelude::*;
use sim::SimPlugins;
use sim::build::ObjectIndex;
use sim::net::{ListenAddr, LocalPlayer, NetMode, NetPlugin};
use sim::profile::Tracker;
use sim::protocol::build::BuildCommand;
use sim::protocol::clock::{GameClock, TICKS_PER_DAY};
use sim::protocol::coords::{Rotation, TilePos};
use sim::protocol::defs::GameData;
use sim::protocol::economy::{Ledger, Money, Wallet};
use sim::protocol::feedback::CommandRejected;
use sim::protocol::jobs::StaffRole;
use sim::protocol::peons::StaffCommand;
use sim::protocol::profile::{ClassRank, ClassReached, PortProfile};
use sim::protocol::research::{
    Factor, Funding, Modifiers, ObjectUnlocks, PortCapabilities, ResearchCommand,
    ResearchCompleted, ResearchState,
};
use sim::protocol::ships::Traffic;
use sim::protocol::site::Site;
use sim::research::{Lab, ResearchRules};

// ---------------------------------------------------------------------------
// Headless helpers

fn server() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, SimPlugins));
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

/// Places an object and says whether it was built.
fn place(app: &mut App, def: &str, x: i32, z: i32, turns: u8) -> bool {
    let before = app.world().resource::<ObjectIndex>().len();
    send(
        app,
        BuildCommand::PlaceObject {
            def: def.into(),
            origin: TilePos::new(x, z, 0),
            rotation: Rotation::quarter_turns(turns),
        },
    );
    app.world().resource::<ObjectIndex>().len() > before
}

fn ticks(app: &mut App, n: u64) {
    for _ in 0..n {
        app.world_mut().run_schedule(FixedUpdate);
    }
}

fn now(app: &App) -> u64 {
    app.world().resource::<GameClock>().tick
}

fn profile(app: &App) -> &PortProfile {
    app.world().resource::<PortProfile>()
}

fn research(app: &App) -> &ResearchState {
    app.world().resource::<ResearchState>()
}

fn balance(app: &App) -> Money {
    app.world().resource::<Wallet>().balance
}

/// The gas-station kit: a landing pad with a pump by its fuel socket, a
/// tank, and a drink cabinet by the crew ramp. Same layout as `truck_stop.rs`.
fn build_kit(app: &mut App) {
    assert!(place(app, "landing_pad", 40, 40, 0));
    assert!(place(app, "fuel_pump", 52, 43, 0));
    assert!(place(app, "fuel_tank", 55, 36, 0));
    assert!(place(app, "drink_cabinet", 35, 43, 1));
}

/// The standard truck stop of `truck_stop.rs`: the kit plus a food cabinet
/// and a bench.
fn build_truck_stop(app: &mut App) {
    build_kit(app);
    assert!(place(app, "food_cabinet", 35, 46, 1));
    assert!(place(app, "bench", 36, 50, 0));
}

/// A small lounge west of the bench: a sofa, a bench and a planter on a
/// floored 4 by 4, designated. Says whether it works. The Truck Stop opens
/// lounges, and the Waystation wants one working.
fn build_lounge(app: &mut App) -> bool {
    let rect = sim::protocol::coords::TileRect::from_corners(
        TilePos::new(20, 34, 0),
        TilePos::new(23, 37, 0),
    );
    send(
        app,
        BuildCommand::PlaceFloor {
            rect,
            floor: sim::protocol::build::FloorId(1),
        },
    );
    let furnished = place(app, "sofa", 20, 34, 0)
        && place(app, "bench", 22, 34, 0)
        && place(app, "planter", 23, 37, 0);
    send(
        app,
        sim::protocol::rooms::RoomCommand::Designate {
            rect,
            kind: "lounge".into(),
            name: None,
        },
    );
    app.update();
    let mut rooms = app
        .world_mut()
        .query::<(&sim::protocol::rooms::Room, &sim::protocol::rooms::RoomStatus)>();
    let working = rooms
        .iter(app.world())
        .any(|(room, status)| room.kind == "lounge" && status.working);
    furnished && working
}

/// An enclosed restroom by the lounge, with a door on its east side, two
/// toilets and a sink, designated; and bins by the ramp. Passengers come
/// with Truck Stop traffic, and a port without either soon smells it.
/// Says whether the restroom works.
fn build_restroom(app: &mut App) -> bool {
    let rect = sim::protocol::coords::TileRect::from_corners(
        TilePos::new(25, 34, 0),
        TilePos::new(28, 37, 0),
    );
    send(
        app,
        BuildCommand::PlaceFloor {
            rect,
            floor: sim::protocol::build::FloorId(1),
        },
    );
    let door = sim::protocol::rooms::Doorway {
        side: sim::protocol::rooms::Side::East,
        offset: 1,
        width: 1,
    };
    for wall in sim::protocol::rooms::bay_walls(
        rect,
        sim::protocol::build::WallId(1),
        &[],
        Some(door),
    ) {
        send(app, wall);
    }
    let furnished = place(app, "toilet_stall", 25, 34, 0)
        && place(app, "toilet_stall", 26, 34, 0)
        && place(app, "sink_unit", 25, 37, 0)
        && place(app, "trash_bin", 37, 41, 0)
        && place(app, "trash_bin", 37, 48, 0);
    send(
        app,
        sim::protocol::rooms::RoomCommand::Designate {
            rect,
            kind: "restroom".into(),
            name: None,
        },
    );
    app.update();
    let mut rooms = app
        .world_mut()
        .query::<(&sim::protocol::rooms::Room, &sim::protocol::rooms::RoomStatus)>();
    let working = rooms
        .iter(app.world())
        .any(|(room, status)| room.kind == "restroom" && status.working);
    furnished && working
}

/// One line of progress, for tracing a run.
fn trace(app: &App) {
    let p = profile(app);
    let clock = app.world().resource::<GameClock>();
    let points = |signal| p.term(signal).map_or(0.0, |t| t.points);
    use sim::protocol::profile::ReputationSignal as S;
    eprintln!(
        "  day {} {:02}:00 class {} rep {:5.1} -> {:5.1} | ships {:5.1} customers {:5.1} clean {:5.1} \
         broken {:5.1} pests {:5.1} | served {:3} takings {:>9} wallet {:>9} research {}",
        clock.day(),
        clock.hour(),
        p.class.0,
        p.reputation,
        p.reputation_target,
        points(S::ShipService),
        points(S::CustomerMood),
        points(S::Cleanliness),
        points(S::Breakdowns),
        points(S::Pests),
        p.stats.ships_served,
        p.stats.cash_earned.whole(),
        balance(app).whole(),
        research(app).completed.len(),
    );
}

fn report(label: &str, app: &App) {
    let p = profile(app);
    let r = research(app);
    let clock = app.world().resource::<GameClock>();
    eprintln!(
        "{label}: day {} {:02}:{:02}, class {} ({}), reputation {:.1} -> {:.1}, appeal {:.1}, \
         traffic x{:.2} tier {}; served {}, takings {}, pads {}; research {} done, {:.1} pts/day; \
         wallet {}",
        clock.day(),
        clock.hour(),
        clock.minute(),
        p.class.0,
        app.world()
            .resource::<GameData>()
            .profile
            .class_name(p.class),
        p.reputation,
        p.reputation_target,
        p.appeal,
        p.traffic_multiplier,
        p.traffic_tier,
        p.stats.ships_served,
        p.stats.cash_earned.whole(),
        p.stats.landing_pads,
        r.completed.len(),
        r.points_per_day,
        balance(app).whole(),
    );
    for term in &p.reputation_terms {
        eprintln!(
            "    {:<14} {:>6.1} pts  {}",
            term.signal.label(),
            term.points,
            term.detail
        );
    }
}

// ---------------------------------------------------------------------------
// Locks on the standard truck stop

#[test]
fn a_locked_object_is_refused_until_its_research_is_done() {
    let mut app = server();
    build_truck_stop(&mut app);
    // Hold the server's own commands to the locks, as a player's are.
    app.world_mut()
        .resource_mut::<ResearchRules>()
        .exempt_server = false;
    assert!(
        !app.world()
            .resource::<ObjectUnlocks>()
            .is_unlocked("neon_sign")
    );
    assert!(
        !place(&mut app, "neon_sign", 30, 50, 0),
        "Neon Dreams first"
    );
    // A class-locked object opens with the class.
    {
        let data = app.world().resource::<GameData>();
        let stairs = app
            .world()
            .resource::<ObjectUnlocks>()
            .lock("stairs")
            .cloned();
        assert_eq!(
            stairs.map(|lock| lock.reason(&data.research, &data.profile)),
            Some("Needs port class: Truck Stop".to_owned())
        );
    }

    // Research it on a tinkering bench.
    assert!(place(&mut app, "research_bench", 30, 30, 0));
    send(
        &mut app,
        ResearchCommand::SetActive(Some("neon_dreams".into())),
    );
    assert_eq!(research(&app).active.as_deref(), Some("neon_dreams"));
    let mut waited = 0;
    while !research(&app).is_completed("neon_dreams") {
        ticks(&mut app, 150);
        waited += 150;
        assert!(waited <= TICKS_PER_DAY * 2, "researched within two days");
    }
    eprintln!("Neon Dreams took {:.1} game hours", waited as f32 / 150.0);
    assert!(
        app.world()
            .resource::<ObjectUnlocks>()
            .is_unlocked("neon_sign")
    );
    assert!(place(&mut app, "neon_sign", 30, 50, 0), "accepted after");
}

// ---------------------------------------------------------------------------
// Pacing

/// A player who builds only a pad, pump, tank and drink cabinet reaches the
/// second class within the first game day or two.
#[test]
fn a_gas_station_becomes_a_truck_stop_in_a_day_or_two() {
    let mut app = server();
    build_kit(&mut app);
    let mut reached = None;
    while now(&app) < TICKS_PER_DAY * 2 {
        ticks(&mut app, 30);
        if now(&app).is_multiple_of(450) {
            trace(&app);
        }
        if profile(&app).class >= ClassRank(1) {
            reached = Some(now(&app));
            break;
        }
    }
    report("kit only", &app);
    let tick = reached.expect("reached Truck Stop within two game days");
    eprintln!(
        "Truck Stop after {:.2} game days",
        tick as f32 / TICKS_PER_DAY as f32
    );
    let p = profile(&app);
    assert_eq!(p.history.len(), 2);
    assert_eq!(p.traffic_tier, 2);
    assert!(p.traffic_multiplier > 1.0);
    // Stairs come with the class.
    assert!(
        app.world()
            .resource::<ObjectUnlocks>()
            .is_unlocked("stairs")
    );
}

/// A player who also builds a bench, researches, adds a second pad, a neon
/// sign, a lounge (the Waystation wants one working), a restroom and a
/// third janitor for the passengers climbs to Waystation. Prints the day
/// each class is reached.
#[test]
fn a_port_climbs_to_waystation() {
    let mut app = server();
    build_kit(&mut app);
    assert!(place(&mut app, "research_bench", 30, 30, 0));
    send(
        &mut app,
        StaffCommand::Hire {
            role: StaffRole::Janitor,
        },
    );
    for project in ["neon_dreams", "bulk_buying", "fatter_hoses", "help_wanted"] {
        send(&mut app, ResearchCommand::Enqueue(project.into()));
    }
    assert_eq!(research(&app).queue.len(), 4);
    let mut reached = vec![0u64];
    let mut sign = false;
    let mut second_pad = false;
    let mut extras = false;
    let mut truck_stop_queued = false;
    let mut technician = false;
    let mut second_janitor = false;
    let mut lounge = false;
    let mut restroom = false;
    let mut third_janitor = false;
    let limit = TICKS_PER_DAY * 14;
    while now(&app) < limit && profile(&app).class < ClassRank(2) {
        ticks(&mut app, 150);
        if now(&app).is_multiple_of(900) {
            trace(&app);
        }
        let class = profile(&app).class;
        if !technician && now(&app) >= TICKS_PER_DAY / 2 {
            send(
                &mut app,
                StaffCommand::Hire {
                    role: StaffRole::Technician,
                },
            );
            technician = true;
        }
        if second_pad && !second_janitor {
            send(
                &mut app,
                StaffCommand::Hire {
                    role: StaffRole::Janitor,
                },
            );
            second_janitor = true;
        }
        if class.index() + 1 > reached.len() {
            reached.push(now(&app));
            report(
                &format!(
                    "reached {}",
                    app.world().resource::<GameData>().profile.class_name(class)
                ),
                &app,
            );
        }
        if !sign
            && research(&app).is_completed("neon_dreams")
            && balance(&app) > Money::credits(2500)
        {
            sign = place(&mut app, "neon_sign", 30, 50, 0);
        }
        if class >= ClassRank(1) && !truck_stop_queued {
            for project in ["roadside_charm", "shelf_stacking"] {
                send(&mut app, ResearchCommand::Enqueue(project.into()));
            }
            truck_stop_queued = true;
        }
        if class >= ClassRank(1) && !second_pad && balance(&app) > Money::credits(6000) {
            second_pad = place(&mut app, "landing_pad", 40, 56, 0)
                && place(&mut app, "fuel_pump", 52, 59, 0);
        }
        if class >= ClassRank(1) && !lounge && balance(&app) > Money::credits(2500) {
            lounge = build_lounge(&mut app);
            assert!(lounge, "the lounge works");
        }
        // Passenger buses come at Truck Stop traffic: give them a loo and
        // someone to mop up after them.
        if lounge && !restroom && balance(&app) > Money::credits(3000) {
            restroom = build_restroom(&mut app);
            assert!(restroom, "the restroom works");
        }
        if restroom && second_janitor && !third_janitor && balance(&app) > Money::credits(2000) {
            send(
                &mut app,
                StaffCommand::Hire {
                    role: StaffRole::Janitor,
                },
            );
            third_janitor = true;
        }
        if second_pad && !extras && balance(&app) > Money::credits(3000) {
            extras = place(&mut app, "pad_light", 40, 40, 0)
                && place(&mut app, "pad_light", 51, 51, 0)
                && place(&mut app, "bench", 36, 50, 0);
        }
    }
    report("end", &app);
    let days: Vec<String> = reached
        .iter()
        .map(|t| format!("{:.2}", *t as f32 / TICKS_PER_DAY as f32))
        .collect();
    eprintln!("classes reached after game days: {}", days.join(", "));
    assert!(
        profile(&app).class >= ClassRank(2),
        "reached Waystation in two weeks"
    );
    assert!(research(&app).completed.len() >= 3);
}

/// Points per day for one to three benches at each funding level, and a
/// real day at normal funding.
#[test]
fn funding_buys_points() {
    let mut app = server();
    let mut table = Vec::new();
    for (bench, x) in [(1, 20), (2, 23), (3, 26)] {
        assert!(place(&mut app, "research_bench", x, 20, 0));
        let mut row = Vec::new();
        for funding in Funding::ALL {
            send(&mut app, ResearchCommand::SetFunding(funding));
            ticks(&mut app, 1);
            row.push(research(&app).points_per_day);
        }
        eprintln!(
            "{bench} bench(es): off {:.1}, low {:.1}, normal {:.1}, high {:.1} points a day",
            row[0], row[1], row[2], row[3]
        );
        assert!(
            row.windows(2).all(|w| w[0] < w[1]),
            "more funding, more points"
        );
        table.push(row);
    }
    for level in 1..4 {
        let gain = |a: usize, b: usize| table[b][level] - table[a][level];
        assert!(gain(1, 2) < gain(0, 1), "each extra bench adds less");
    }
    // A day at normal funding with three benches.
    send(&mut app, ResearchCommand::SetFunding(Funding::Normal));
    let (points, wallet) = (research(&app).points, balance(&app));
    ticks(&mut app, TICKS_PER_DAY);
    let made = research(&app).points - points;
    assert!((made - table[2][2]).abs() < 0.5, "made {made} in a day");
    let paid = wallet - balance(&app);
    eprintln!("a day at normal funding cost {paid}");
    assert!(paid > Money::credits(300) && paid <= Money::credits(360));
}

// ---------------------------------------------------------------------------
// Over the network

fn app(mode: NetMode) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, SimPlugins.set(NetPlugin { mode })));
    app.finish();
    app.cleanup();
    app
}

/// Updates server and client until `done` holds, running `ticks` extra
/// simulation ticks on the server each frame.
fn run_until(
    server: &mut App,
    client: &mut App,
    ticks: u32,
    what: &str,
    mut done: impl FnMut(&mut App, &mut App) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        for _ in 0..ticks {
            server.world_mut().run_schedule(FixedUpdate);
        }
        server.update();
        client.update();
        if done(server, client) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn client_place(client: &mut App, def: &str, x: i32, z: i32) {
    client.world_mut().write_message(BuildCommand::PlaceObject {
        def: def.into(),
        origin: TilePos::new(x, z, 0),
        rotation: Rotation::default(),
    });
}

fn drain<M: Message + Clone>(app: &mut App) -> Vec<M> {
    app.world_mut()
        .resource_mut::<Messages<M>>()
        .drain()
        .collect()
}

#[test]
fn a_client_sees_progress_and_drives_research() {
    let mut server = app(NetMode::Host { port: 0 });
    server.update();
    let port = server.world().resource::<ListenAddr>().0.port();
    let mut client = app(NetMode::Join {
        addr: SocketAddr::new(Ipv4Addr::LOCALHOST.into(), port),
    });
    run_until(&mut server, &mut client, 0, "the client to join", |_, c| {
        let w = c.world();
        w.resource::<LocalPlayer>().entity.is_some()
            && w.get_resource::<Site>().is_some()
            && w.get_resource::<PortProfile>().is_some()
            && w.get_resource::<ResearchState>().is_some()
            && w.get_resource::<Modifiers>().is_some()
            && w.get_resource::<ObjectUnlocks>().is_some()
            && w.get_resource::<PortCapabilities>().is_some()
    });
    {
        let w = client.world();
        let p = w.resource::<PortProfile>();
        assert_eq!(p.class, ClassRank::FIRST);
        assert!(!p.objectives.is_empty(), "objectives replicate");
        assert!(!p.reputation_terms.is_empty(), "the breakdown replicates");
        let r = w.resource::<ResearchState>();
        assert_eq!(r.funding, Funding::Normal);
        assert_eq!(
            r.status.len(),
            w.resource::<GameData>().research.projects.len()
        );
        assert!(!w.resource::<ObjectUnlocks>().is_unlocked("neon_sign"));
        assert!(w.resource::<ObjectUnlocks>().is_unlocked("research_bench"));
    }

    // A locked object is refused, with the reason.
    client_place(&mut client, "neon_sign", 30, 50);
    let mut reasons = Vec::new();
    run_until(&mut server, &mut client, 0, "the refusal", |_, c| {
        reasons.extend(drain::<CommandRejected>(c).into_iter().map(|r| r.reason));
        !reasons.is_empty()
    });
    assert_eq!(reasons, ["Needs research: Neon Dreams"]);

    // Research commands from the client take effect.
    client_place(&mut client, "research_bench", 30, 30);
    for command in [
        ResearchCommand::SetFunding(Funding::High),
        ResearchCommand::SetActive(Some("bulk_buying".into())),
        ResearchCommand::Enqueue("neon_dreams".into()),
    ] {
        client.world_mut().write_message(command);
    }
    run_until(
        &mut server,
        &mut client,
        0,
        "the research commands",
        |_, c| {
            let r = c.world().resource::<ResearchState>();
            r.funding == Funding::High
                && r.active.as_deref() == Some("bulk_buying")
                && r.queue == ["neon_dreams"]
                && r.benches == 1
        },
    );

    // Finish both quickly and watch the results arrive.
    server.world_mut().resource_mut::<Lab>().points = 100.0;
    let mut completed = Vec::new();
    run_until(
        &mut server,
        &mut client,
        1,
        "research to complete",
        |_, c| {
            completed.extend(drain::<ResearchCompleted>(c).into_iter().map(|m| m.project));
            let w = c.world();
            w.resource::<ResearchState>().completed == ["bulk_buying", "neon_dreams"]
                && w.resource::<Modifiers>().get(Factor::WholesaleCost) < 1.0
                && w.resource::<ObjectUnlocks>().is_unlocked("neon_sign")
                && completed.len() == 2
        },
    );
    assert_eq!(completed, ["bulk_buying", "neon_dreams"]);
    assert!(
        (client
            .world()
            .resource::<Modifiers>()
            .get(Factor::WholesaleCost)
            - 0.9)
            .abs()
            < 1e-6
    );

    // Now the sign builds.
    client_place(&mut client, "neon_sign", 30, 50);
    run_until(&mut server, &mut client, 0, "the sign", |_, c| {
        c.world().resource::<ObjectIndex>().len() == 2
    });

    // A promotion replicates and is announced.
    {
        let world = server.world_mut();
        world.resource_mut::<Traffic>().refuelled = 8;
        world.resource_mut::<Ledger>().all_time.landing_fees = Money::credits(3000);
        world.resource_mut::<Tracker>().reputation = 45.0;
    }
    let mut announced = Vec::new();
    run_until(&mut server, &mut client, 5, "the promotion", |_, c| {
        announced.extend(drain::<ClassReached>(c));
        c.world().resource::<PortProfile>().class == ClassRank(1) && !announced.is_empty()
    });
    assert_eq!(announced[0].name, "Truck Stop");
    assert_eq!(announced[0].traffic_tier, 2);
    assert_eq!(client.world().resource::<PortProfile>().traffic_tier, 2);
}
