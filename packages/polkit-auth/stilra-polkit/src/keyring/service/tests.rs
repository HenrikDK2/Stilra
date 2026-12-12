//! Multiple callbacks can end in one bus read. The visible card may be any
//! one of them, including a callback from a later departure in the batch.

use super::{Exchange, Key, NAME, Props, Service, Session};
use crate::keyring::{Poll, Prompter, SignalWatch};
use stilra_dbus::{Message, Value, own_name, testing::TestBus};

#[test]
fn one_dispatch_reports_every_callback_closed_by_departing_clients() {
    let Some(daemon) = TestBus::start() else {
        return;
    };
    let mut bus = daemon.peer().bus;
    let mut prompter = Prompter {
        name: own_name(&mut bus, NAME, 0).unwrap(),
        bus,
        service: Service::default(),
        pending: Default::default(),
        poll: &Poll::new().unwrap(),
        signals: &mut SignalWatch::shutdown_only().unwrap(),
        stop: false,
    };

    for sender in [":1.10", ":1.11"] {
        for path in ["/first", "/second"] {
            prompter.service.sessions.insert(
                Key {
                    sender: sender.into(),
                    path: path.into(),
                },
                Session {
                    exchange: Exchange::new().unwrap(),
                    props: Props::default(),
                    waiting: true,
                },
            );
        }

        let name = Value::String(sender.into());
        let mut departure = Message::signal(
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "NameOwnerChanged",
            vec![name.clone(), name, Value::String(String::new())],
        );
        departure.sender = Some("org.freedesktop.DBus".into());
        prompter.pending.push_back(departure);
    }

    let stopped = prompter.pump().unwrap();
    assert!(prompter.service.sessions.is_empty());
    let unique: std::collections::HashSet<_> = stopped.iter().collect();
    assert_eq!(
        unique.len(),
        4,
        "any one of the four prompts could be visible"
    );
}
