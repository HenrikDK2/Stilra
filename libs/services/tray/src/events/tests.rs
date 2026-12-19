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
