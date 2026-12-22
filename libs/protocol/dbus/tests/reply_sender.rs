//! A reply is accepted only from the peer the call went to.

use std::os::linux::net::SocketAddrExt;
use std::{
    io::{Read, Write},
    os::{
        fd::AsFd,
        unix::net::{SocketAddr, UnixListener},
    },
    thread,
};

use stilra_dbus::{Connection, Kind, Message, Value};
use stilra_test::{Ready, wait_ready};

fn reply(serial: u32, sender: &str, text: &str) -> Vec<u8> {
    let mut message = Message::call("org.example.S", "/a", "org.example.I", "M", vec![]);
    message.kind = Kind::Return;
    message.destination = None;
    message.path = None;
    message.interface = None;
    message.member = None;
    message.reply_serial = Some(serial);
    message.sender = Some(sender.into());
    message.body = vec![Value::String(text.into())];
    message.serial = 9;
    message.encode().unwrap()
}

/// Any peer may send one to us: the bus passes the reply serial on.
fn signal_posing_as_reply(serial: u32) -> Vec<u8> {
    let mut message = Message::signal("/a", "org.example.I", "S", vec![]);
    message.reply_serial = Some(serial);
    message.sender = Some(":1.99".into());
    message.serial = 9;
    message.encode().unwrap()
}

/// Accept one client, complete SASL, then send `frames`.
fn scripted_peer(name: &str, frames: Vec<Vec<u8>>) -> thread::JoinHandle<()> {
    let listener = UnixListener::bind_addr(&SocketAddr::from_abstract_name(name).unwrap()).unwrap();

    thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut seen = Vec::new();
        let mut chunk = [0; 4096];

        let mut read_until = |socket: &mut std::os::unix::net::UnixStream, end: &[u8]| {
            while !seen.windows(end.len()).any(|window| window == end) {
                let count = socket.read(&mut chunk).unwrap();
                assert_ne!(count, 0);
                seen.extend_from_slice(&chunk[..count]);
            }
        };

        read_until(&mut socket, b"\r\n");
        socket
            .write_all(b"OK 0123456789abcdef0123456789abcdef\r\n")
            .unwrap();
        read_until(&mut socket, b"BEGIN\r\n");

        for frame in frames {
            socket.write_all(&frame).unwrap();
        }

        // Hold the connection open until the client drops it. One read is not enough: it can
        // return the client's first call, and closing then breaks the client's next write.
        while matches!(socket.read(&mut chunk), Ok(count) if count > 0) {}
    })
}

#[test]
fn replies_from_the_wrong_sender_are_dropped() {
    let name = format!("stilra-dbus-reply-sender-{}", std::process::id());
    let peer = scripted_peer(
        &name,
        vec![
            reply(2, ":1.99", "spoofed peer reply"),
            reply(3, ":1.7", "spoofed bus reply"),
            reply(2, ":1.7", "peer reply"),
            reply(3, "org.freedesktop.DBus", "bus reply"),
        ],
    );
    let mut bus = Connection::connect(&format!("unix:abstract={name}")).unwrap();
    let call = Message::call(":1.7", "/a", "org.example.I", "M", vec![]);
    assert_eq!(bus.send(call).unwrap(), 2);
    assert_eq!(bus.send(Message::bus("GetId", vec![])).unwrap(), 3);
    let mut received = Vec::new();

    while received.len() < 2 {
        match wait_ready(bus.as_fd(), bus.wants_write()) {
            Ready::Writable => bus.flush().unwrap(),
            Ready::Readable => received.extend(bus.poll_read().unwrap()),
        }
    }

    let texts: Vec<_> = received.iter().map(|message| &message.body[0]).collect();
    assert!(matches!(texts[0], Value::String(text) if text == "peer reply"));
    assert!(matches!(texts[1], Value::String(text) if text == "bus reply"));
    assert_eq!(received.len(), 2);

    drop(bus);
    peer.join().unwrap();
}

#[test]
fn a_signal_never_answers_a_call() {
    let name = format!("stilra-dbus-signal-reply-{}", std::process::id());
    let peer = scripted_peer(&name, vec![signal_posing_as_reply(2)]);
    let mut bus = Connection::connect(&format!("unix:abstract={name}")).unwrap();
    let call = Message::call(":1.7", "/a", "org.example.I", "M", vec![]);
    assert_eq!(bus.send(call).unwrap(), 2);
    let mut received = Vec::new();

    while received.is_empty() {
        match wait_ready(bus.as_fd(), bus.wants_write()) {
            Ready::Writable => bus.flush().unwrap(),
            Ready::Readable => received.extend(bus.poll_read().unwrap()),
        }
    }

    // Callers match their answer by this serial alone.
    assert_eq!(received[0].kind, Kind::Signal);
    assert_eq!(received[0].reply_serial, None);

    drop(bus);
    peer.join().unwrap();
}
