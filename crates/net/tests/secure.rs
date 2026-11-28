//! Authenticated connections over real UDP on loopback: the right secret
//! gets in, a wrong one does not, and hosting asks a pretend router (never a
//! real one) only when the game is opened to friends.

use std::net::{Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use net::portmap::fake::{Behaviour, FakeGateway};
use net::portmap::{AddressKind, Config, Outcome};
use net::{
    ConnectionStatus, HostLink, HostOptions, HostReachability, HostRequest, HostRoute, HostSession,
    JoinCode, ListenAddr, LocalPlayer, NetMode, NetPlugin, SessionSecret, Via,
};
use protocol::players::Player;

fn app(mode: NetMode, options: Option<HostOptions>) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, NetPlugin { mode }));
    if let Some(options) = options {
        app.insert_resource(options);
    }
    app.finish();
    app.cleanup();
    app
}

fn host(options: Option<HostOptions>) -> App {
    let mut server = app(NetMode::Host { port: 0 }, options);
    server.update();
    server
}

fn loopback(server: &App) -> SocketAddr {
    let port = server.world().resource::<ListenAddr>().0.port();
    SocketAddr::new(Ipv4Addr::LOCALHOST.into(), port)
}

/// Updates every app until `done` holds, or `limit` passes.
fn run_for(apps: &mut [&mut App], limit: Duration, mut done: impl FnMut(&mut [&mut App]) -> bool) -> bool {
    let deadline = Instant::now() + limit;
    loop {
        for app in apps.iter_mut() {
            app.update();
        }
        if done(apps) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn joined(app: &App) -> bool {
    app.world().resource::<LocalPlayer>().entity.is_some()
}

fn players(server: &mut App) -> usize {
    let mut query = server.world_mut().query::<&Player>();
    query.iter(server.world()).count()
}

#[test]
fn in_process_join_uses_the_hidden_secret() {
    let mut server = host(None);
    let mut client = app(NetMode::Join { addr: loopback(&server) }, None);
    assert!(
        run_for(&mut [&mut server, &mut client], Duration::from_secs(10), |apps| joined(apps[1])),
        "the in-process client joins"
    );
    assert_eq!(*client.world().resource::<ConnectionStatus>(), ConnectionStatus::Connected);
    // The host's own client can see and change its hosting.
    let link = client.world().get_resource::<HostLink>().expect("a link");
    assert!(!link.reachability().is_open());
    assert_eq!(link.join_code(), None, "a solo game shows no code");
}

#[test]
fn a_join_code_with_the_right_secret_connects() {
    let mut server = host(None);
    let code = server
        .world()
        .resource::<HostSession>()
        .code_for(loopback(&server));
    // Through the text, as a friend would paste it.
    let pasted = JoinCode::parse(&code.to_string()).unwrap();
    let mut client = app(NetMode::Connect(pasted), None);
    assert!(
        run_for(&mut [&mut server, &mut client], Duration::from_secs(10), |apps| joined(apps[1])),
        "the client with the code joins"
    );
    assert!(
        client.world().get_resource::<HostLink>().is_none(),
        "a remote client cannot control hosting"
    );
}

#[test]
fn a_wrong_secret_is_refused() {
    let mut server = host(None);
    let wrong = JoinCode::udp(loopback(&server), SessionSecret::random());
    let mut intruder = app(NetMode::Connect(wrong), None);
    // A right one alongside shows the host is answering meanwhile.
    let right = server.world().resource::<HostSession>().loopback_code();
    let mut friend = app(NetMode::Connect(right), None);
    let friend_in = run_for(
        &mut [&mut server, &mut intruder, &mut friend],
        Duration::from_secs(10),
        |apps| joined(apps[2]),
    );
    assert!(friend_in, "the friend joins");
    run_for(&mut [&mut server, &mut intruder, &mut friend], Duration::from_secs(2), |_| false);
    assert!(!joined(&intruder), "the wrong secret never gets a player");
    assert_eq!(*intruder.world().resource::<ConnectionStatus>(), ConnectionStatus::Connecting);
    assert_eq!(players(&mut server), 1, "only the friend has a player");
}

#[test]
fn joining_an_address_with_no_host_in_process_fails_at_once() {
    // Port 9 (discard): nothing of ours hosts there.
    let mut client = app(
        NetMode::Join {
            addr: "127.0.0.1:9".parse().unwrap(),
        },
        None,
    );
    client.update();
    assert!(client.should_exit().is_some());
    assert!(matches!(
        client.world().resource::<ConnectionStatus>(),
        ConnectionStatus::Failed(_)
    ));
}

#[test]
fn a_mangled_code_never_becomes_a_connection() {
    let code = JoinCode::udp("127.0.0.1:7777".parse().unwrap(), SessionSecret::random()).to_string();
    let mut mangled = code.clone();
    let at = mangled.len() - 3;
    let replacement = if &mangled[at..at + 1] == "Z" { "Y" } else { "Z" };
    mangled.replace_range(at..at + 1, replacement);
    // `NetMode::Connect` takes a parsed code, so nothing is sent.
    assert!(JoinCode::parse(&mangled).is_err());
    assert!(matches!(
        JoinCode::parse(&code).unwrap().route,
        HostRoute::Udp(addr) if addr.port() == 7777
    ));
}

fn fake_options(gateway: &FakeGateway, open: bool) -> HostOptions {
    HostOptions {
        open,
        portmap_config: Config::natpmp_only(gateway.addr()),
        lease: Duration::from_secs(120),
        ..Default::default()
    }
}

fn reachability(server: &App) -> HostReachability {
    server.world().resource::<HostReachability>().clone()
}

#[test]
fn a_solo_game_never_asks_the_router() {
    let gateway = FakeGateway::start(Behaviour::default()).unwrap();
    let mut server = host(Some(fake_options(&gateway, false)));
    run_for(&mut [&mut server], Duration::from_millis(500), |_| false);
    assert!(matches!(reachability(&server), HostReachability::Closed));
    assert_eq!(gateway.requests(), 0);
}

#[test]
fn hosting_for_friends_maps_the_port_and_makes_an_internet_code() {
    let gateway = FakeGateway::start(Behaviour::default()).unwrap();
    let mut server = host(Some(fake_options(&gateway, true)));
    assert!(run_for(&mut [&mut server], Duration::from_secs(5), |apps| {
        matches!(reachability(apps[0]), HostReachability::Open { .. })
    }));
    let port = server.world().resource::<HostSession>().port;
    let HostReachability::Open { address, via } = reachability(&server) else {
        unreachable!()
    };
    assert!(matches!(via, Via::Router(_)));
    assert_eq!(address, SocketAddr::new(Ipv4Addr::new(81, 2, 69, 160).into(), port));
    let link = server.world().resource::<HostLink>().clone();
    let code = link.join_code().expect("a code");
    assert_eq!(code.route, HostRoute::Udp(address));
    assert_eq!(link.internet_code(), Some(code));
    assert_eq!(gateway.mappings().len(), 1);

    // The app ending removes the mapping.
    drop(server);
    assert!(gateway.mappings().is_empty(), "removed on shutdown");
}

#[test]
fn behind_another_router_the_code_is_for_this_network_only() {
    let gateway = FakeGateway::start(Behaviour {
        external_ip: Ipv4Addr::new(192, 168, 88, 2),
        ..Default::default()
    })
    .unwrap();
    let mut server = host(Some(fake_options(&gateway, true)));
    assert!(run_for(&mut [&mut server], Duration::from_secs(5), |apps| {
        matches!(reachability(apps[0]), HostReachability::Unreachable(_))
    }));
    let state = reachability(&server);
    assert!(matches!(
        &state,
        HostReachability::Unreachable(Outcome::NotReachable {
            kind: AddressKind::Private,
            ..
        })
    ));
    assert!(state.summary().contains("another router"));
    assert!(state.next_step().unwrap().contains("own network"));
    let link = server.world().resource::<HostLink>().clone();
    assert_eq!(link.internet_code(), None, "no code that cannot work");
    if let Some(lan) = link.join_code() {
        assert_eq!(Some(lan), link.lan_code());
    }
    // The router still holds a mapping, removed with the app.
    assert_eq!(gateway.mappings().len(), 1);
    drop(server);
    assert!(gateway.mappings().is_empty());
}

#[test]
fn a_running_game_opens_and_closes_without_restarting() {
    let gateway = FakeGateway::start(Behaviour::default()).unwrap();
    let mut server = host(Some(fake_options(&gateway, false)));
    let mut client = app(NetMode::Join { addr: loopback(&server) }, None);
    assert!(run_for(&mut [&mut server, &mut client], Duration::from_secs(10), |apps| joined(apps[1])));
    assert_eq!(gateway.requests(), 0);

    // The host's own client opens it, as a menu toggle would.
    let link = client.world().resource::<HostLink>().clone();
    link.open();
    assert!(run_for(&mut [&mut server, &mut client], Duration::from_secs(5), |_| {
        link.internet_code().is_some()
    }));
    assert!(matches!(link.reachability(), HostReachability::Open { .. }));
    assert!(joined(&client), "the host's own player stays in");

    link.close();
    assert!(run_for(&mut [&mut server, &mut client], Duration::from_secs(5), |_| {
        !link.reachability().is_open() && gateway.mappings().is_empty()
    }));
    assert_eq!(link.join_code(), None);

    // Server-side, by message, as a dedicated server's console would.
    server.world_mut().write_message(HostRequest::Open);
    assert!(run_for(&mut [&mut server, &mut client], Duration::from_secs(5), |apps| {
        matches!(reachability(apps[0]), HostReachability::Open { .. })
    }));
}

#[test]
fn a_refusing_router_leaves_a_lan_code_and_can_be_asked_again() {
    let gateway = FakeGateway::start(Behaviour {
        refuse: true,
        ..Default::default()
    })
    .unwrap();
    let mut server = host(Some(fake_options(&gateway, true)));
    assert!(run_for(&mut [&mut server], Duration::from_secs(5), |apps| {
        matches!(reachability(apps[0]), HostReachability::Unreachable(Outcome::Refused { .. }))
    }));
    gateway.set(|b| b.refuse = false);
    server.world_mut().write_message(HostRequest::Open);
    assert!(run_for(&mut [&mut server], Duration::from_secs(5), |apps| {
        matches!(reachability(apps[0]), HostReachability::Open { .. })
    }));
}

#[test]
fn without_portmap_a_given_public_address_is_used() {
    let gateway = FakeGateway::start(Behaviour::default()).unwrap();
    let mut server = host(Some(HostOptions {
        open: true,
        portmap: false,
        public_address: Some("81.2.69.161:0".parse().unwrap()),
        ..fake_options(&gateway, true)
    }));
    run_for(&mut [&mut server], Duration::from_millis(200), |_| false);
    let port = server.world().resource::<HostSession>().port;
    match reachability(&server) {
        HostReachability::Open {
            address,
            via: Via::Configured,
        } => assert_eq!(address, SocketAddr::new(Ipv4Addr::new(81, 2, 69, 161).into(), port)),
        other => panic!("expected open at the given address, got {other:?}"),
    }
    assert_eq!(gateway.requests(), 0, "--no-portmap never asks the router");
}
