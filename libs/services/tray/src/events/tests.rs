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
