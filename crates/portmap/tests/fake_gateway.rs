//! The whole mapping path against a pretend NAT-PMP router on loopback.

use std::net::Ipv4Addr;
use std::time::Duration;

use portmap::fake::{Behaviour, FakeGateway};
use portmap::{AddressKind, Config, Event, Keeper, Lease, MapRequest, Method, Outcome, Refusal};

fn request(port: u16) -> MapRequest {
    MapRequest {
        lease: Duration::from_secs(120),
        ..MapRequest::udp(port)
    }
}

#[test]
fn maps_renews_and_removes() {
    let gateway = FakeGateway::start(Behaviour::default()).unwrap();
    let config = Config::natpmp_only(gateway.addr());
    let outcome = portmap::map(&request(7777), &config);
    let Outcome::Mapped(mapping) = &outcome else {
        panic!("expected a mapping, got {outcome:?}");
    };
    assert_eq!(mapping.method, Method::NatPmp);
    assert_eq!(mapping.external_port, 7777);
    assert_eq!(mapping.lease, Lease::Finite(Duration::from_secs(120)));
    assert_eq!(mapping.kind(), AddressKind::Public);
    assert_eq!(
        outcome.reachable_at(),
        Some("81.2.69.160:7777".parse().unwrap())
    );
    assert_eq!(gateway.mappings().len(), 1);

    let renewed = portmap::renew(mapping, &config).unwrap();
    assert!(renewed.same_place_as(mapping));

    portmap::unmap(&renewed, &config).unwrap();
    assert!(gateway.mappings().is_empty());
    assert_eq!(gateway.deletes(), 1);
}

#[test]
fn a_taken_port_moves_up() {
    let gateway = FakeGateway::start(Behaviour {
        taken: vec![7777, 7778],
        ..Default::default()
    })
    .unwrap();
    let outcome = portmap::map(&request(7777), &Config::natpmp_only(gateway.addr()));
    assert_eq!(outcome.mapping().unwrap().external_port, 7779);
}

#[test]
fn a_shorter_lease_is_honoured() {
    let gateway = FakeGateway::start(Behaviour {
        max_lifetime: 30,
        ..Default::default()
    })
    .unwrap();
    let outcome = portmap::map(&request(7777), &Config::natpmp_only(gateway.addr()));
    assert_eq!(
        outcome.mapping().unwrap().lease,
        Lease::Finite(Duration::from_secs(30))
    );
}

#[test]
fn double_nat_is_reported_as_not_reachable() {
    let gateway = FakeGateway::start(Behaviour {
        external_ip: Ipv4Addr::new(192, 168, 50, 2),
        ..Default::default()
    })
    .unwrap();
    let outcome = portmap::map(&request(7777), &Config::natpmp_only(gateway.addr()));
    match &outcome {
        Outcome::NotReachable { kind, mapping } => {
            assert_eq!(*kind, AddressKind::Private);
            assert_eq!(mapping.external_port, 7777);
        }
        other => panic!("expected not reachable, got {other:?}"),
    }
    assert_eq!(outcome.reachable_at(), None);
    assert!(outcome.summary().contains("another router"));
    // Still a mapping on the router, so it still has to be removed.
    assert!(outcome.mapping().is_some());
}

#[test]
fn carrier_nat_is_reported_as_not_reachable() {
    let gateway = FakeGateway::start(Behaviour {
        external_ip: Ipv4Addr::new(100, 99, 1, 2),
        ..Default::default()
    })
    .unwrap();
    let outcome = portmap::map(&request(7777), &Config::natpmp_only(gateway.addr()));
    assert!(matches!(
        outcome,
        Outcome::NotReachable {
            kind: AddressKind::CarrierNat,
            ..
        }
    ));
    assert!(outcome.summary().contains("internet provider"));
}

#[test]
fn refusal_and_silence() {
    let gateway = FakeGateway::start(Behaviour {
        refuse: true,
        ..Default::default()
    })
    .unwrap();
    let outcome = portmap::map(&request(7777), &Config::natpmp_only(gateway.addr()));
    assert!(
        matches!(
            outcome,
            Outcome::Refused {
                reason: Refusal::NotAuthorized,
                port: 7777
            }
        ),
        "{outcome:?}"
    );

    gateway.set(|b| b.silent = true);
    let outcome = portmap::map(&request(7777), &Config::natpmp_only(gateway.addr()));
    assert!(matches!(outcome, Outcome::NoGateway { port: 7777 }), "{outcome:?}");
}

#[test]
fn keeper_renews_and_removes_on_stop() {
    let gateway = FakeGateway::start(Behaviour {
        max_lifetime: 2,
        ..Default::default()
    })
    .unwrap();
    let keeper = Keeper::start(request(7777), Config::natpmp_only(gateway.addr())).unwrap();
    let first = keeper.wait(Duration::from_secs(5)).expect("an outcome");
    assert!(matches!(first, Event::Outcome(Outcome::Mapped(_))), "{first:?}");
    // A two second lease renews after one.
    let next = keeper.wait(Duration::from_secs(5)).expect("a renewal");
    assert!(matches!(next, Event::Renewed(_)), "{next:?}");
    assert_eq!(gateway.mappings().len(), 1);
    let removed = keeper.stop();
    assert_eq!(removed, Some(Ok(())));
    assert!(gateway.mappings().is_empty());
}

#[test]
fn keeper_reports_a_lost_mapping_and_gets_it_back() {
    let gateway = FakeGateway::start(Behaviour {
        max_lifetime: 2,
        ..Default::default()
    })
    .unwrap();
    let keeper = Keeper::start(request(7777), Config::natpmp_only(gateway.addr())).unwrap();
    assert!(matches!(
        keeper.wait(Duration::from_secs(5)),
        Some(Event::Outcome(Outcome::Mapped(_)))
    ));
    gateway.set(|b| b.silent = true);
    let mut lost = false;
    for _ in 0..10 {
        match keeper.wait(Duration::from_secs(5)) {
            Some(Event::Lost { port: 7777, .. }) => {
                lost = true;
                break;
            }
            Some(Event::RenewFailed { .. }) => continue,
            other => panic!("unexpected {other:?}"),
        }
    }
    assert!(lost, "the lease ran out");
    // Dropping removes nothing more and does not hang.
    drop(keeper);
}

#[test]
fn keeper_after_a_failure_waits_to_be_stopped() {
    let gateway = FakeGateway::start(Behaviour {
        refuse: true,
        ..Default::default()
    })
    .unwrap();
    let keeper = Keeper::start(request(7777), Config::natpmp_only(gateway.addr())).unwrap();
    assert!(matches!(
        keeper.wait(Duration::from_secs(5)),
        Some(Event::Outcome(Outcome::Refused { .. }))
    ));
    assert_eq!(keeper.stop(), None, "nothing to remove");
}
