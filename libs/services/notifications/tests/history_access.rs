//! The history control interface answers on its private name only, never on the public one.

use std::panic::{AssertUnwindSafe, catch_unwind};
use stilra_dbus::testing::TestBus;
use stilra_dbus::{Kind, Message, Value};
use stilra_notifications::{NAME, Server};

const HISTORY_NAME: &str = "org.stilra.Notifications";

fn snapshot(destination: &str) -> Message {
    Message::call(
        destination,
        "/org/stilra/Notifications",
        "org.stilra.Notifications",
        "Snapshot",
        vec![],
    )
}

#[test]
fn a_caller_addressing_the_public_name_cannot_read_or_act_on_history() {
    let Some(bus) = TestBus::start() else { return };
    let mut daemon = bus.peer();
    let mut server = Server::attach(&mut daemon.bus).unwrap();

    while server.claim_event().is_none() {
        let message = daemon.receive(|_| true);

        server.dispatch(&mut daemon.bus, &message).unwrap();
    }

    let serial = daemon
        .bus
        .send(Message::bus(
            "GetNameOwner",
            vec![Value::String(NAME.into())],
        ))
        .unwrap();
    let owner = loop {
        let message = daemon.receive(|_| true);

        if message.reply_serial == Some(serial) {
            break match message.body.as_slice() {
                [Value::String(owner)] => owner.clone(),
                body => panic!("unexpected owner {body:?}"),
            };
        }

        server.dispatch(&mut daemon.bus, &message).unwrap();
    };

    std::thread::spawn(move || {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            loop {
                let message = daemon.receive(|message| message.kind == Kind::Call);

                server.dispatch(&mut daemon.bus, &message).unwrap();
            }
        }));
    });

    let mut app = bus.peer();

    for destination in [NAME, owner.as_str()] {
        let serial = app.bus.send(snapshot(destination)).unwrap();
        let reply = app.receive(|message| message.reply_serial == Some(serial));

        assert_eq!(
            reply.error_name.as_deref(),
            Some("org.freedesktop.DBus.Error.AccessDenied")
        );
    }

    let serial = app.bus.send(snapshot(HISTORY_NAME)).unwrap();

    assert_eq!(app.reply(serial).kind, Kind::Return);
}
