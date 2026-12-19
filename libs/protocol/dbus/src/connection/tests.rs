use super::*;
use crate::Value;
use std::io::Write;
use std::os::unix::net::UnixStream;

fn connected_pair() -> (Connection, UnixStream) {
    let (client, server) = UnixStream::pair().unwrap();
    client.set_nonblocking(true).unwrap();
    let conn = Connection::for_test(client);
    (conn, server)
}

#[test]
fn read_available_stops_at_max_poll_messages() {
    let (mut conn, mut server) = connected_pair();
    let total = MAX_POLL_MESSAGES + 500;
    let writer = std::thread::spawn(move || {
        for serial in 1..=total as u32 {
            let mut msg = Message::signal("/", "org.example.Test", "Ping", vec![]);
            msg.serial = serial;
            let bytes = msg.encode().unwrap();
            server.write_all(&bytes).unwrap();
        }
    });

    let mut received = 0usize;
    let mut batches = 0usize;
    while received < total {
        let batch = conn.poll_read().unwrap();
        if !batch.is_empty() {
            if batches == 0 {
                assert!(
                    batch.len() < total,
                    "first poll_read should cap before draining all {total} messages"
                );
            }
            received += batch.len();
            batches += 1;
        } else {
            std::thread::yield_now();
        }
    }

    writer.join().unwrap();
    assert_eq!(received, total);
    assert!(batches >= 2);
}

#[test]
fn read_available_stops_at_max_poll_bytes() {
    let (mut conn, mut server) = connected_pair();
    // Send 6 MiB of valid signals (six 1 MiB payloads) > MAX_POLL_BYTES (4 MiB).
    let payload = vec![0x55u8; 1024 * 1024];
    let count = 6usize;
    let writer = std::thread::spawn(move || {
        for serial in 1..=count as u32 {
            let mut msg = Message::signal(
                "/",
                "org.example.Test",
                "Blob",
                vec![Value::Bytes(payload.clone())],
            );
            msg.serial = serial;
            let bytes = msg.encode().unwrap();
            server.write_all(&bytes).unwrap();
        }
    });

    let mut received = 0usize;
    let mut batches = 0usize;
    while received < count {
        let batch = conn.poll_read_packed().unwrap();
        if !batch.is_empty() {
            if batches == 0 {
                assert!(
                    batch.len() < count,
                    "first poll_read should stop near MAX_POLL_BYTES"
                );
            }
            received += batch.len();
            batches += 1;
        } else {
            std::thread::yield_now();
        }
    }

    writer.join().unwrap();
    assert_eq!(received, count);
    assert!(batches >= 2);
}
