//! A framed message that is too big to decode is dropped without losing the
//! connection or the messages around it.

use std::os::linux::net::SocketAddrExt;
use std::{
    io::{Read, Write},
    os::{
        fd::AsFd,
        unix::net::{SocketAddr, UnixListener},
    },
    thread,
};

use stilra_dbus::{Connection, Message, Type, Value};
use stilra_test::{Ready, wait_ready};

/// A call whose single `ay` argument holds `count` bytes, as encoded wire bytes.
fn call_with_bytes(member: &str, count: usize) -> Vec<u8> {
    let body = vec![Value::Array(Type::Basic('y'), vec![Value::Byte(7)])];
    let mut message = Message::call("org.example.S", "/a", "org.example.I", member, body);
    message.serial = 2;
    let mut frame = message.encode().unwrap();
    let length_at = frame.len() - 5;

    frame[length_at..length_at + 4].copy_from_slice(&(count as u32).to_le_bytes());
    frame.resize(length_at + 4 + count, 7);
    frame[4..8].copy_from_slice(&((4 + count) as u32).to_le_bytes());

    frame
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

        // Hold the connection open until the client has read everything.
        let _ = socket.read(&mut chunk);
    })
}

#[test]
fn oversize_message_is_dropped_and_the_next_one_arrives() {
    let name = format!("stilra-dbus-oversize-{}", std::process::id());
    let peer = scripted_peer(
        &name,
        vec![
            call_with_bytes("Huge", 2_200_000),
            call_with_bytes("Normal", 16),
        ],
    );
    let mut bus = Connection::connect(&format!("unix:abstract={name}")).unwrap();
    let mut received = Vec::new();

    while received.is_empty() {
        match wait_ready(bus.as_fd(), bus.wants_write()) {
            Ready::Writable => bus.flush().unwrap(),
            Ready::Readable => received.extend(bus.poll_read().unwrap()),
        }
    }

    assert_eq!(received.len(), 1);
    assert_eq!(received[0].member.as_deref(), Some("Normal"));

    drop(bus);
    peer.join().unwrap();
}
