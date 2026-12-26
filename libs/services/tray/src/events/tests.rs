use super::*;
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixListener};

/// A tray on a bus that accepts and never answers.
fn tray(name: &str) -> (UnixListener, Tray) {
    let listener = UnixListener::bind_addr(&SocketAddr::from_abstract_name(name).unwrap()).unwrap();
    let mut bus = Connection::connect(&format!("unix:abstract={name}")).unwrap();
    let watcher_name = own_name(&mut bus, NAME, DO_NOT_QUEUE).unwrap();
    let watcher_owner = NameWatch::name(&mut bus, NAME).unwrap();
    let tray = Tray {
        bus,
        watcher_name,
        watcher_owner,
        host_name: "host".into(),
        registrations: Vec::new(),
        lookups: Vec::new(),
        next_id: 0,
        snapshot: None,
        menu: None,
        activation: None,
    };

    (listener, tray)
}

#[test]
fn one_sender_cannot_take_every_slot() {
    let (_listener, mut tray) = tray(&format!("stilra-tray-sender-{}", std::process::id()));

    for index in 0..LIMIT {
        tray.lookup(&format!("org.example.Greedy{index}"), "/Item", Some(":1.7"))
            .unwrap();
    }

    assert_eq!(tray.lookups.len(), SENDER_LIMIT);

    tray.lookup("org.example.Other", "/Item", Some(":1.8"))
        .unwrap();
    tray.lookup("org.example.Snapshot", "/Item", None).unwrap();

    assert_eq!(tray.lookups.len(), SENDER_LIMIT + 2);
}

#[test]
fn snapshot_keeps_distinct_paths_in_watcher_order_and_limits_before_deduplication() {
    let (_listener, mut tray) = tray(&format!("stilra-tray-order-{}", std::process::id()));
    tray.lookup("org.example.App", "/Gone", None).unwrap();
    let mut items = vec![Value::String("org.example.App/Z".into()); LIMIT];
    items[1] = Value::String("org.example.App/A".into());
    items.push(Value::String("org.example.App/Outside".into()));
    let snapshot = Message::bus("Get", vec![]).reply(vec![Value::Variant(Box::new(Value::Array(
        stilra_dbus::Type::Basic('s'),
        items,
    )))]);

    tray.receive_snapshot(&snapshot).unwrap();
    let paths: Vec<_> = tray
        .lookups
        .iter()
        .map(|entry| entry.path.as_str())
        .collect();
    assert_eq!(paths, ["/Z", "/A"]);
}

#[test]
fn dropping_items_in_snapshot_sends_remove_match() {
    use std::io::{Read, Write};

    let name = format!("stilra-tray-removematch-{}", std::process::id());
    let (listener, mut tray) = tray(&name);
    let (mut peer, _) = listener.accept().unwrap();
    peer.set_nonblocking(true).unwrap();

    // Complete SASL EXTERNAL so queued D-Bus frames flush to `peer`.
    tray.bus.flush().unwrap();
    peer.write_all(b"OK 0123456789abcdef0123456789abcdef\r\n")
        .unwrap();
    let _ = tray.bus.poll_read().unwrap();

    tray.lookup("org.example.Gone", "/Item", None).unwrap();
    tray.bus.flush().unwrap();
    let mut drain = [0u8; 4096];
    while peer.read(&mut drain).is_ok_and(|n| n > 0) {}

    let empty_snapshot = Message::bus("Get", vec![]).reply(vec![Value::Variant(Box::new(
        Value::Array(stilra_dbus::Type::Basic('s'), Vec::new()),
    ))]);
    tray.receive_snapshot(&empty_snapshot).unwrap();
    tray.bus.flush().unwrap();

    let mut sent = Vec::new();
    let mut buf = [0u8; 4096];
    while let Ok(n) = peer.read(&mut buf) {
        if n == 0 {
            break;
        }
        sent.extend_from_slice(&buf[..n]);
    }

    assert!(
        sent.windows(b"RemoveMatch".len())
            .any(|w| w == b"RemoveMatch"),
        "expected RemoveMatch to be sent when snapshot drops watched item"
    );
}

#[test]
fn registration_bursts_queue_one_followup_even_after_a_failed_snapshot() {
    let (_listener, mut tray) = tray(&format!("stilra-tray-burst-{}", std::process::id()));
    tray.request_snapshot(":1.9").unwrap();
    let first = tray.snapshot.as_ref().unwrap().serial;
    for _ in 0..64 {
        tray.request_snapshot(":1.9").unwrap();
    }
    assert_eq!(tray.snapshot.as_ref().unwrap().serial, first);
    let mut failure = Message::bus("Get", vec![]).error("org.example.Failed", "test");
    failure.reply_serial = Some(first);
    failure.sender = Some(BUS.into());
    assert!(!tray.handle(&failure).unwrap());
    let next = tray.snapshot.as_ref().unwrap();
    assert_eq!(next.serial, first + 1);
    assert!(!next.dirty);
    failure.reply_serial = Some(next.serial);
    assert!(!tray.handle(&failure).unwrap());
    assert!(tray.snapshot.is_none());
}

#[test]
fn only_an_error_to_the_last_primary_click_refuses_it() {
    let (_listener, mut tray) = tray(&format!("stilra-tray-refused-{}", std::process::id()));
    tray.registrations.push(Registration {
        handle: 3,
        name: ":1.9".into(),
        path: "/Item".into(),
        owner: ":1.9".into(),
        pending: None,
        dirty: false,
        item: None,
    });
    let answer = |serial: u32, sender: &str, refused: bool| {
        let call = Message::bus("Activate", vec![]);
        let mut reply = if refused {
            call.error("org.freedesktop.DBus.Error.UnknownMethod", "")
        } else {
            call.reply(vec![])
        };
        reply.reply_serial = Some(serial);
        reply.sender = Some(sender.into());
        reply
    };

    tray.activate(3, (1, 2), false, Some("token")).unwrap();
    let click = tray.activation.as_ref().unwrap().serial;
    // The app does not know the token method, and a stranger answers the click.
    assert!(!tray.handle(&answer(click - 1, ":1.9", true)).unwrap());
    assert!(!tray.handle(&answer(click, ":1.8", true)).unwrap());
    assert_eq!(tray.refused(), None);
    assert!(tray.handle(&answer(click, ":1.9", true)).unwrap());
    assert_eq!(tray.refused(), Some(3));

    tray.activate(3, (1, 2), false, None).unwrap();
    assert_eq!(tray.refused(), None);
    let click = tray.activation.as_ref().unwrap().serial;
    assert!(!tray.handle(&answer(click, ":1.9", false)).unwrap());
    assert!(tray.activation.is_none());

    tray.activate(3, (1, 2), true, None).unwrap();
    assert!(tray.activation.is_none(), "a middle click opens no menu");
}
