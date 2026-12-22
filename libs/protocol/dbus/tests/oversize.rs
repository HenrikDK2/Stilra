//! A framed message that is too big to decode is dropped without losing the
//! connection or the messages around it.

mod scripted_peer;

use scripted_peer::scripted_peer;
use std::os::fd::AsFd;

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
