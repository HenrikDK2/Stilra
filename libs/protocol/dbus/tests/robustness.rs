//! Damaged D-Bus messages fail cleanly: no panic, hang or huge allocation.

use stilra_dbus::{Message, Type, Value};
use stilra_test::{AllocationProbe, robustness};

#[global_allocator]
static ALLOCATOR: AllocationProbe = AllocationProbe;

fn sample() -> Message {
    let dictionary = Value::Array(
        Type::Entry(Box::new(Type::Basic('s')), Box::new(Type::Basic('v'))),
        vec![Value::Entry(
            Box::new(Value::String("key".into())),
            Box::new(Value::Variant(Box::new(Value::U32(7)))),
        )],
    );
    let body = vec![
        Value::String("text".into()),
        Value::Path("/org/example".into()),
        Value::Array(Type::Basic('u'), vec![Value::U32(1), Value::U32(2)]),
        Value::Struct(vec![Value::Byte(1), Value::Double(2.5), Value::Bool(true)]),
        dictionary,
        Value::Variant(Box::new(Value::Signature("a{sv}".into()))),
    ];

    let mut message = Message::call(
        "org.example.Service",
        "/org/example",
        "org.example.Interface",
        "Method",
        body,
    );
    message.serial = 1;

    message
}

#[test]
fn decoder_survives_damaged_messages() {
    let call = sample().encode().unwrap();
    let mut signal = Message::signal("/a", "org.example.I", "Changed", vec![Value::I64(-1)]);
    signal.serial = 2;
    let signal = signal.encode().unwrap();

    robustness("dbus", &[&call, &signal], |bytes| {
        let _ = Message::decode(bytes);
        let _ = Message::decode_packed(bytes);
    });
}

/// An `ay` of `count` bytes on the wire: a one-byte array message, patched.
fn byte_array_frame(count: usize) -> Vec<u8> {
    let body = vec![Value::Array(Type::Basic('y'), vec![Value::Byte(7)])];
    let mut message = Message::call("org.example.S", "/a", "org.example.I", "M", body);
    message.serial = 1;
    let mut frame = message.encode().unwrap();
    let length_at = frame.len() - 5;

    frame[length_at..length_at + 4].copy_from_slice(&(count as u32).to_le_bytes());
    frame.resize(length_at + 4 + count, 7);

    frame[4..8].copy_from_slice(&((4 + count) as u32).to_le_bytes());

    frame
}

#[test]
fn huge_byte_array_is_rejected_but_icon_sized_one_decodes() {
    // Each decoded byte costs a 32-byte `Value`: 64 MiB of wire must not become 2 GiB.
    assert!(Message::decode(&byte_array_frame(64 << 20)).is_err());
    assert!(Message::decode(&byte_array_frame((2 << 20) + 1)).is_err());
    assert!(Message::decode(&byte_array_frame(2 << 20)).is_ok());
}

#[test]
fn signature_parser_survives_damaged_text() {
    let signature: &[u8] = b"a{sv}(ii)aaya(sa{ss})v";

    robustness("dbus signature", &[signature], |bytes| {
        if let Ok(text) = std::str::from_utf8(bytes) {
            let _ = Type::parse(text);
        }
    });
}

#[test]
fn signature_length_nesting_and_encoding_limits() {
    assert!(Type::parse("").unwrap().is_empty());
    assert_eq!(Type::parse(&"y".repeat(255)).unwrap().len(), 255);
    assert!(Type::parse(&"y".repeat(256)).is_err());
    assert!(Type::parse(&format!("{}y", "a".repeat(32))).is_ok());
    assert!(Type::parse(&format!("{}y", "a".repeat(33))).is_err());

    for signature in ["a", "a{sv", "(u", "é", "s\0"] {
        assert!(Type::parse(signature).is_err(), "{signature:?}");
    }
}

#[test]
fn big_endian_reply_rejects_truncation_and_invalid_boolean() {
    // Reply serial (field 5) and body signature (field 8) end at byte 31.
    #[rustfmt::skip]
    let mut frame = vec![
        // Big endian, method return, no flags, version 1.
        b'B', 2, 0, 1,
        // Body length 4, serial 10, header field array length 15.
        0, 0, 0, 4,
        0, 0, 0, 10,
        0, 0, 0, 15,
        // Field 5 (reply serial): variant "u" holding 1.
        5, 1, b'u', 0, 0, 0, 0, 1,
        // Field 8 (signature): variant "g" holding "b".
        8, 1, b'g', 0, 1, b'b', 0,
        // Padding to the 8-byte body boundary.
        0,
        // Body: boolean true.
        0, 0, 0, 1,
    ];
    let message = Message::decode(&frame).unwrap();
    assert_eq!(message.kind, stilra_dbus::Kind::Return);
    assert_eq!(message.reply_serial, Some(1));
    assert_eq!(message.body, [Value::Bool(true)]);

    for end in 0..frame.len() {
        assert!(
            Message::decode(&frame[..end]).is_err(),
            "prefix length {end}"
        );
    }

    *frame.last_mut().unwrap() = 2;
    assert!(Message::decode(&frame).is_err());
}

#[test]
fn packed_bytes_match_array_encoding_and_decode_as_an_array() {
    for bytes in [vec![], vec![0], vec![0, 128, 255]] {
        let mut message = sample();
        message.body = vec![
            Value::Byte(1),
            Value::Variant(Box::new(Value::Array(
                Type::Basic('y'),
                bytes.iter().copied().map(Value::Byte).collect(),
            ))),
            Value::U64(7),
        ];
        let expected = message.encode().unwrap();
        let body = message.body.clone();
        message.body[1] = Value::Variant(Box::new(Value::Bytes(bytes)));
        let frame = message.encode().unwrap();
        assert_eq!(frame, expected);
        assert_eq!(Message::decode_packed(&frame).unwrap().body, message.body);
        assert_eq!(Message::decode(&frame).unwrap().body, body);
    }
}

#[test]
fn packed_bytes_obey_array_size_and_element_depth_limits() {
    let mut message = sample();
    message.body = vec![Value::Bytes(vec![0; (64 << 20) + 1])];
    assert!(message.encode().is_err());

    for bytes in [vec![], vec![1]] {
        let empty = bytes.is_empty();
        let mut value = Value::Bytes(bytes);
        for _ in 0..64 {
            value = Value::Variant(Box::new(value));
        }
        message.body = vec![value];
        assert_eq!(message.encode().is_ok(), empty);
    }
}

#[test]
fn packed_decode_checks_byte_lengths_and_shared_item_budget() {
    let mut frame = byte_array_frame(3);
    let at = frame.len() - 7;
    frame[at..at + 4].copy_from_slice(&4u32.to_le_bytes());
    assert!(Message::decode_packed(&frame).is_err());
    assert!(Message::decode_packed(&byte_array_frame((2 << 20) + 1)).is_err());

    let mut message = sample();
    message.body = vec![Value::Bytes(vec![7; 2 << 20]), Value::Bytes(vec![])];
    let frame = message.encode().unwrap();
    assert_eq!(Message::decode_packed(&frame).unwrap().body, message.body);
    message.body.push(Value::Bytes(vec![1]));
    assert!(Message::decode_packed(&message.encode().unwrap()).is_err());
}
