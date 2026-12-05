//! Daemon message decoding fails closed: unknown opcodes, truncation,
//! corrupted bytes, forged counts and fd indices are errors, never panics.

mod protocol_support;

use protocol_support::{NODE, decode_bytes, every_event, int, message};
use stilra_pipewire::Error;
use stilra_pipewire::frame::{Frame, HEADER_SIZE, MessageHeader};
use stilra_pipewire::protocol::opcode::{client_node_event, core_event};
use stilra_pipewire::protocol::{CoreEvent, DaemonEvent, ID_INVALID, Interface, decode};

const INTERFACES: [Interface; 4] = [
    Interface::Core,
    Interface::Client,
    Interface::Registry,
    Interface::ClientNode,
];

/// Decodes `payload` under `header` as every interface; only checks that
/// nothing panics.
fn decode_as_anything(header: MessageHeader, payload: &[u8]) {
    let frame = Frame {
        header,
        payload,
        consumed: HEADER_SIZE + payload.len(),
    };

    for interface in INTERFACES {
        let _ = decode(&frame, interface);
    }
}

fn header_of(bytes: &[u8]) -> MessageHeader {
    stilra_pipewire::frame::decode(bytes, usize::MAX)
        .unwrap()
        .unwrap()
        .header
}

#[test]
fn unknown_opcode_is_reported_per_interface() {
    let cases = [
        (Interface::Core, 0, 9),
        (Interface::Client, 1, 2),
        (Interface::Registry, 2, 2),
        (Interface::ClientNode, NODE, 12),
    ];

    for (interface, object, opcode) in cases {
        let bytes = message(object, opcode, 0, |builder| int(builder, 0));

        assert_eq!(
            decode_bytes(&bytes, interface).unwrap_err(),
            Error::UnknownOpcode { object, opcode }
        );
    }
}

#[test]
fn every_truncated_payload_fails_without_panic() {
    for scripted in every_event() {
        let header = header_of(&scripted.bytes);
        let payload = &scripted.bytes[HEADER_SIZE..];

        for cut in 0..payload.len() {
            let frame = Frame {
                header,
                payload: &payload[..cut],
                consumed: HEADER_SIZE + cut,
            };

            assert!(decode(&frame, scripted.interface).is_err(), "cut {cut}");
        }
    }
}

#[test]
fn corrupted_bytes_never_panic() {
    for scripted in every_event() {
        let header = header_of(&scripted.bytes);
        let mut payload = scripted.bytes[HEADER_SIZE..].to_vec();

        for index in 0..payload.len() {
            for flip in [0x01, 0x80, 0xff] {
                payload[index] ^= flip;
                decode_as_anything(header, &payload);
                payload[index] ^= flip;
            }
        }
    }
}

#[test]
fn fd_index_beyond_message_fds_fails() {
    let add_mem = message(0, core_event::ADD_MEM, 1, |builder| {
        int(builder, 4);
        builder.id(2);
        builder.fd(1);
        int(builder, 0);
    });

    assert!(decode_bytes(&add_mem, Interface::Core).is_err());

    let activation = message(NODE, client_node_event::SET_ACTIVATION, 0, |builder| {
        int(builder, 50);
        builder.fd(0);
        int(builder, 9);
        int(builder, 0);
        int(builder, 2048);
    });

    assert!(decode_bytes(&activation, Interface::ClientNode).is_err());
}

#[test]
fn missing_or_negative_required_fd_fails() {
    for raw in [i64::from(ID_INVALID), -1, -5, 1 << 40] {
        let transport = message(NODE, client_node_event::TRANSPORT, 2, |builder| {
            builder.fd(0);
            builder.fd(raw);
            int(builder, 5);
            int(builder, 0);
            int(builder, 4096);
        });

        assert!(
            decode_bytes(&transport, Interface::ClientNode).is_err(),
            "{raw}"
        );
    }
}

#[test]
fn forged_buffer_counts_fail() {
    let too_many = message(NODE, client_node_event::PORT_USE_BUFFERS, 0, |builder| {
        for value in [1, 0, 0, 0] {
            int(builder, value);
        }

        int(builder, 65);
    });
    let negative = message(NODE, client_node_event::PORT_USE_BUFFERS, 0, |builder| {
        for value in [1, 0, 0, 0] {
            int(builder, value);
        }

        builder.int(-1);
    });
    let short = message(NODE, client_node_event::PORT_USE_BUFFERS, 0, |builder| {
        for value in [1, 0, 0, 0] {
            int(builder, value);
        }

        int(builder, 3);
    });

    let decode_node = |bytes| decode_bytes(bytes, Interface::ClientNode).map(|_| ());
    assert_eq!(decode_node(&too_many), Err(Error::TooLarge));
    assert!(decode_node(&negative).is_err());
    assert!(decode_node(&short).is_err());
}

#[test]
fn bad_direction_and_missing_command_fail() {
    let direction = message(NODE, client_node_event::REMOVE_PORT, 0, |builder| {
        int(builder, 2);
        int(builder, 0);
    });
    let command = message(NODE, client_node_event::COMMAND, 0, |builder| {
        builder.none()
    });

    assert!(decode_bytes(&direction, Interface::ClientNode).is_err());
    assert!(decode_bytes(&command, Interface::ClientNode).is_err());
}

#[test]
fn extra_trailing_fields_are_ignored() {
    let done = message(0, core_event::DONE, 0, |builder| {
        int(builder, 0);
        int(builder, 3);
        builder.string("field from a newer daemon");
    });

    let message = decode_bytes(&done, Interface::Core).unwrap();

    assert!(matches!(
        message.event,
        DaemonEvent::Core(CoreEvent::Done { id: 0, seq: 3 })
    ));
}

#[test]
fn set_param_with_wrong_param_type_fails() {
    let set_param = message(NODE, client_node_event::SET_PARAM, 0, |builder| {
        builder.id(2);
        int(builder, 0);
        int(builder, 7);
    });

    assert_eq!(
        decode_bytes(&set_param, Interface::ClientNode).unwrap_err(),
        Error::UnexpectedType
    );
}
