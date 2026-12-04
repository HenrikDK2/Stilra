//! Native protocol v3 framing: encode, incremental decode, fd accounting.

use shared_pipewire::Error;
use shared_pipewire::frame::{
    FdCursor, HEADER_SIZE, MAX_FDS, MAX_PAYLOAD_SIZE, MessageHeader, begin_message, decode,
    end_message,
};

const LIMIT: usize = 64 * 1024;

fn message(out: &mut Vec<u8>, object_id: u32, opcode: u8, seq: u32, payload: &[u8], n_fds: u32) {
    let start = begin_message(out, object_id, opcode, seq);
    out.extend_from_slice(payload);
    end_message(out, start, n_fds).unwrap();
}

#[test]
fn header_is_byte_exact() {
    let mut out = vec![0xee];

    message(&mut out, 2, 5, 9, &[1, 2, 3, 4, 5, 6, 7, 8], 1);

    let mut expected = vec![0xee];

    for word in [2u32, (5 << 24) | 8, 9, 1] {
        expected.extend(word.to_le_bytes());
    }

    expected.extend([1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(out, expected);
}

#[test]
fn stream_split_at_every_byte_decodes_the_same() {
    let mut stream = Vec::new();
    message(&mut stream, 0, 1, 0, &[0xaa; 24], 0);
    message(&mut stream, 3, 2, 1, &[], 2);
    message(&mut stream, 7, 255, 2, &[0x55; 8], 0);

    let expected = [
        (
            MessageHeader {
                object_id: 0,
                opcode: 1,
                size: 24,
                seq: 0,
                n_fds: 0,
            },
            vec![0xaa; 24],
        ),
        (
            MessageHeader {
                object_id: 3,
                opcode: 2,
                size: 0,
                seq: 1,
                n_fds: 2,
            },
            vec![],
        ),
        (
            MessageHeader {
                object_id: 7,
                opcode: 255,
                size: 8,
                seq: 2,
                n_fds: 0,
            },
            vec![0x55; 8],
        ),
    ];

    for split in 0..=stream.len() {
        // Receive buffer filled in two reads; decode after each one.
        let mut buffer = Vec::new();
        let mut decoded = Vec::new();

        for chunk in [&stream[..split], &stream[split..]] {
            buffer.extend_from_slice(chunk);

            while let Some(frame) = decode(&buffer, LIMIT).unwrap() {
                decoded.push((frame.header, frame.payload.to_vec()));
                buffer.drain(..frame.consumed);
            }
        }

        assert_eq!(decoded, expected, "split at {split}");
        assert!(buffer.is_empty());
    }
}

#[test]
fn incomplete_input_needs_more() {
    let mut stream = Vec::new();
    message(&mut stream, 1, 1, 1, &[0; 16], 0);

    assert_eq!(decode(&stream[..HEADER_SIZE - 1], LIMIT), Ok(None));
    assert_eq!(decode(&stream[..stream.len() - 1], LIMIT), Ok(None));

    let frame = decode(&stream, LIMIT).unwrap().unwrap();
    assert_eq!(frame.consumed, stream.len());
    assert_eq!(frame.payload.len(), 16);
}

#[test]
fn oversized_payload_is_rejected_from_the_header_alone() {
    let mut header = Vec::new();

    for word in [1u32, (1 << 24) | 0x1_0001, 0, 0] {
        header.extend(word.to_le_bytes());
    }

    assert_eq!(decode(&header, 0x1_0000), Err(Error::TooLarge));
    assert_eq!(decode(&header, 0x1_0001), Ok(None));
}

#[test]
fn too_many_fds_in_header_is_rejected() {
    let mut header = Vec::new();

    for word in [1u32, 1 << 24, 0, MAX_FDS as u32 + 1] {
        header.extend(word.to_le_bytes());
    }

    assert_eq!(decode(&header, LIMIT), Err(Error::TooLarge));
}

#[test]
fn end_message_rejects_payload_over_wire_limit() {
    let mut out = vec![9];
    let start = begin_message(&mut out, 1, 1, 0);
    out.resize(out.len() + MAX_PAYLOAD_SIZE + 1, 0);

    assert_eq!(end_message(&mut out, start, 0), Err(Error::TooLarge));
    assert_eq!(out, [9]);
}

#[test]
fn fd_cursor_hands_out_fds_in_message_order() {
    let mut cursor = FdCursor::new();
    cursor.receive(3).unwrap();

    assert_eq!(cursor.take(2), Ok(0..2));
    assert_eq!(cursor.take(0), Ok(2..2));
    assert_eq!(cursor.unclaimed(), 1);
    assert_eq!(cursor.compact(), 2);

    cursor.receive(1).unwrap();
    assert_eq!(cursor.take(2), Ok(0..2));
    assert_eq!(cursor.unclaimed(), 0);
}

#[test]
fn fd_cursor_fails_closed() {
    let mut cursor = FdCursor::new();
    cursor.receive(1).unwrap();

    assert!(matches!(cursor.take(2), Err(Error::Malformed(_))));
    assert_eq!(cursor.take(1), Ok(0..1), "failed take claims nothing");
    assert!(matches!(cursor.take(u32::MAX), Err(Error::Malformed(_))));

    assert_eq!(cursor.receive(MAX_FDS), Err(Error::TooLarge));
    assert_eq!(cursor.receive(usize::MAX), Err(Error::TooLarge));
}
