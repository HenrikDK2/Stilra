//! Callback ownership and readiness progress on private buses.

use super::{Exchange, FAILED, Key, NAME, PATH, PROMPTER, Props, Service, Session};
use crate::keyring::{BUS, Poll, Prompter, SignalWatch};
use std::os::fd::AsFd;
use stilra_dbus::{
    Kind, Message, Value, own_name,
    testing::{ScriptedPeer, TestBus},
};

fn request(
    server: &mut ScriptedPeer,
    caller: &mut ScriptedPeer,
    member: &str,
    body: Vec<Value>,
) -> (u32, Message) {
    let serial = caller
        .bus
        .send(Message::call(NAME, PATH, PROMPTER, member, body))
        .unwrap();
    let call =
        server.receive(|call| call.kind == Kind::Call && call.member.as_deref() == Some(member));
    (serial, call)
}

fn begin(
    service: &mut Service,
    server: &mut ScriptedPeer,
    caller: &mut ScriptedPeer,
) -> (Key, Message) {
    let path = "/callback";
    let (serial, call) = request(
        server,
        caller,
        "BeginPrompting",
        vec![Value::Path(path.into())],
    );
    let key = Key {
        sender: call.sender.clone().unwrap(),
        path: path.into(),
    };
    service.begin(&mut server.bus, &call, key.clone()).unwrap();
    let reply = caller.receive(|reply| reply.reply_serial == Some(serial));
    (key, reply)
}

#[test]
fn duplicate_begin_preserves_queued_and_visible_callbacks() {
    let Some(daemon) = TestBus::start() else {
        return;
    };
    let mut server = daemon.peer();
    let mut caller = daemon.peer();
    let serial = server.bus.request_name(NAME, 0).unwrap();
    server.reply(serial);
    let mut service = Service::default();

    for visible in [false, true] {
        let (key, reply) = begin(&mut service, &mut server, &mut caller);
        assert_eq!(reply.kind, Kind::Return);
        let original = service.sessions[&key].exchange.begin();
        let peer = Exchange::new().unwrap();
        let (serial, call) = request(
            &mut server,
            &mut caller,
            "PerformPrompt",
            vec![
                Value::Path(key.path.clone()),
                Value::String("password".into()),
                Value::dict_sv([("title".into(), Value::String("Original prompt".into()))]),
                Value::String(peer.begin()),
            ],
        );
        service
            .perform(&mut server.bus, &call, key.clone())
            .unwrap();
        caller.reply(serial);
        let showing = visible.then(|| service.jobs.pop_front().unwrap());

        let (_, reply) = begin(&mut service, &mut server, &mut caller);
        assert_eq!(reply.kind, Kind::Error);
        assert_eq!(reply.error_name.as_deref(), Some(FAILED));
        assert_eq!(service.sessions.len(), 1);
        let session = &service.sessions[&key];
        assert_eq!(session.exchange.begin(), original);
        assert_eq!(session.props.title, "Original prompt");
        assert!(session.waiting);
        assert_eq!(service.jobs.len(), usize::from(!visible));
        let job = showing.as_ref().or_else(|| service.jobs.front()).unwrap();
        assert!(job.key == key);
        assert_eq!(job.props.title, "Original prompt");

        let stopped = service.stop(&mut server.bus, key.clone());
        assert!(stopped == vec![key]);
        assert!(service.jobs.is_empty());
        assert!(service.sessions.is_empty());
    }

    let (_, reply) = begin(&mut service, &mut server, &mut caller);
    assert_eq!(
        reply.kind,
        Kind::Return,
        "a stopped callback may begin again"
    );
}

#[test]
fn bus_readiness_disarms_writes_after_flushing() {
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

    // Model write interest left armed as the last buffered write completes.
    assert!(!prompter.bus.wants_write());
    prompter
        .poll
        .watch_service(prompter.bus.as_fd(), BUS, true, true, false)
        .unwrap();

    // The bound also makes stale level-triggered write interest fail promptly.
    for _ in 0..8 {
        let Some(token) = prompter.poll.try_wait().unwrap() else {
            return;
        };
        assert_eq!(token, BUS);
        prompter.requeue(token).unwrap();
    }

    panic!("the drained bus kept reporting writable readiness");
}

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
