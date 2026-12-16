//! How the notification server claims org.freedesktop.Notifications when the name is taken.

use std::panic::{AssertUnwindSafe, catch_unwind};
use stilra_dbus::testing::{ScriptedPeer, TestBus};
use stilra_dbus::{ALLOW_REPLACEMENT, Kind, Value};
use stilra_notifications::{Claim, NAME, Server};

fn foreign(bus: &TestBus, flags: u32) -> ScriptedPeer {
    let mut peer = bus.peer();
    let serial = peer.bus.request_name(NAME, flags).unwrap();

    assert_eq!(peer.reply(serial).body, [Value::U32(1)]);

    peer
}

/// Dispatches the peer's traffic through a fresh server until its claim settles.
fn claim(peer: &mut ScriptedPeer, server: &mut Server) -> Claim {
    loop {
        let message = peer.receive(|_| true);

        server.dispatch(&mut peer.bus, &message).unwrap();

        if let Some(claim) = server.claim_event() {
            return claim;
        }
    }
}

fn unique(peer: &mut ScriptedPeer) -> String {
    let serial = peer
        .bus
        .send(stilra_dbus::Message::bus(
            "GetNameOwner",
            vec![Value::String(NAME.into())],
        ))
        .unwrap();

    match peer.reply(serial).body.as_slice() {
        [Value::String(owner)] => owner.clone(),
        body => panic!("unexpected owner {body:?}"),
    }
}

#[test]
fn takes_over_from_a_foreign_daemon_that_allows_replacement() {
    let Some(bus) = TestBus::start() else { return };
    let _plasma = foreign(&bus, ALLOW_REPLACEMENT);
    let mut peer = bus.peer();
    let mut server = Server::attach(&mut peer.bus).unwrap();

    assert_eq!(claim(&mut peer, &mut server), Claim::Serving);
}

#[test]
fn waits_for_a_foreign_daemon_and_takes_the_name_when_it_leaves() {
    let Some(bus) = TestBus::start() else { return };
    let mut plasma = foreign(&bus, 0);
    let owner = unique(&mut plasma);
    // Nobody owns the private history name, so the bus rejects the probe.
    let mut peer = bus.peer();
    let mut server = Server::attach(&mut peer.bus).unwrap();

    assert_eq!(claim(&mut peer, &mut server), Claim::Waiting { owner });

    drop(plasma);

    assert_eq!(claim(&mut peer, &mut server), Claim::Serving);
}

#[test]
fn a_second_daemon_stands_down_instead_of_failing() {
    let Some(bus) = TestBus::start() else { return };
    let mut first = bus.peer();
    let mut running = Server::attach(&mut first.bus).unwrap();

    assert_eq!(claim(&mut first, &mut running), Claim::Serving);

    let owner = unique(&mut first);

    // The running daemon keeps answering while the second one probes it.
    std::thread::spawn(move || {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            loop {
                let Some(message) =
                    first.receive_until_closed(|message| message.kind == Kind::Call)
                else {
                    return;
                };

                running.dispatch(&mut first.bus, &message).unwrap();
            }
        }));
    });

    let mut peer = bus.peer();
    let mut second = Server::attach(&mut peer.bus).unwrap();

    assert_eq!(claim(&mut peer, &mut second), Claim::Duplicate { owner });
}
