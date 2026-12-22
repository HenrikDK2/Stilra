//! Damaged D-Bus messages fail cleanly: no panic, hang or huge allocation.

use stilra_dbus::{Message, Type, Value};
use stilra_test::{AllocationProbe, robustness};

/// Most live heap one decode of a hostile message may hold.
const PEAK_LIMIT: usize = 128 << 20;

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
    frame.truncate(length_at + 4);
    // Not `resize`: unoptimized, it takes most of a second for 64 MiB.
    frame.extend_from_slice(&vec![7; count]);

    frame[4..8].copy_from_slice(&((4 + count) as u32).to_le_bytes());

    frame
}

#[test]
fn huge_unpacked_byte_array_is_rejected() {
    // Each unpacked byte costs a 48-byte `Value`: 64 MiB of wire must not become 3 GiB.
    assert!(Message::decode(&byte_array_frame(64 << 20)).is_err());
}

#[test]
fn unpacked_byte_array_decodes_just_below_the_limit() {
    assert!(Message::decode(&byte_array_frame(1 << 20)).is_err());
    assert!(Message::decode(&byte_array_frame((1 << 20) - 16)).is_ok());
}

#[test]
fn huge_packed_byte_array_is_rejected_but_icon_sized_one_decodes() {
    // Packed bytes cost one byte each, so notification images up to 4 MiB decode.
    assert!(Message::decode_packed(&byte_array_frame(64 << 20)).is_err());
    assert!(Message::decode_packed(&byte_array_frame(4 << 20)).is_ok());
}

/// A call frame holding an array of `count` times `value`.
fn encoded_array(element: &Type, value: &Value, count: usize) -> Vec<u8> {
    let mut message = sample();
    message.body = vec![Value::Array(element.clone(), vec![value.clone(); count])];

    message.encode().unwrap()
}

/// [`encoded_array`] for a `value` whose bytes are all zero, without encoding every element:
/// that takes far longer than the decoding under test.
fn zeros_array(element: &Type, value: &Value, count: usize) -> Vec<u8> {
    let mut frame = encoded_array(element, value, 2);
    let more = (count - 2) * (encoded_array(element, value, 3).len() - frame.len());
    let body = u32::from_le_bytes(frame[4..8].try_into().unwrap()) as usize;
    let length_at = frame.len() - body;

    for at in [4, length_at] {
        let length = u32::from_le_bytes(frame[at..at + 4].try_into().unwrap());
        frame[at..at + 4].copy_from_slice(&(length + more as u32).to_le_bytes());
    }
    frame.extend_from_slice(&vec![0; more]);

    frame
}

fn empty_array(element: &Type) -> (Type, Value) {
    (
        Type::Array(Box::new(element.clone())),
        Value::Array(element.clone(), vec![]),
    )
}

#[test]
fn directly_built_arrays_equal_encoded_ones() {
    let (arrays, empty) = empty_array(&wide_struct(251));
    let wide = Value::Struct(vec![Value::Byte(0); 252]);

    for (element, value) in [(arrays, empty), (wide_struct(252), wide)] {
        assert_eq!(
            zeros_array(&element, &value, 9),
            encoded_array(&element, &value, 9)
        );
    }
}

fn peak_decoding(frame: &[u8], packed: bool) -> usize {
    AllocationProbe::reset();
    let _ = if packed {
        Message::decode_packed(frame)
    } else {
        Message::decode(frame)
    };

    AllocationProbe::peak().unwrap()
}

/// A struct of `fields` bytes, whose clone costs a node per field.
fn wide_struct(fields: usize) -> Type {
    Type::Struct(vec![Type::Basic('y'); fields])
}

#[test]
fn empty_arrays_of_wide_structs_stay_within_the_memory_budget() {
    // Empty arrays of wide structs: each clones its element type.
    let (arrays, empty) = empty_array(&wide_struct(251));
    let frame = zeros_array(&arrays, &empty, 131_000);
    assert!(frame.len() < (2 << 20));
    let peak = peak_decoding(&frame, false);
    println!("aa(y*251) peak {peak}");
    assert!(peak < PEAK_LIMIT, "aa peak {peak}");
}

#[test]
fn wide_structs_stay_within_the_memory_budget() {
    // Wide structs: every field is a `Value`.
    let wide = Value::Struct(vec![Value::Byte(0); 252]);
    let frame = zeros_array(&wide_struct(252), &wide, 20_000);
    assert!(frame.len() < (6 << 20));
    let peak = peak_decoding(&frame, false);
    println!("a(y*252) peak {peak}");
    assert!(peak < PEAK_LIMIT, "a(y*252) peak {peak}");
}

#[test]
fn a_large_packed_image_stays_small() {
    let peak = peak_decoding(&byte_array_frame(4 << 20), true);
    assert!(peak < 16 << 20, "ay peak {peak}");
}

#[test]
fn unknown_header_fields_are_bounded() {
    // Field 200: a variant holding a long run of empty arrays of wide structs.
    let mut frame = sample().encode().unwrap();
    let fields_length = u32::from_le_bytes(frame[12..16].try_into().unwrap()) as usize;
    let body_start = (16 + fields_length).next_multiple_of(8);
    let mut fields = frame[16..16 + fields_length].to_vec();
    let signature = format!("aa({})", "y".repeat(251));

    fields.resize((16 + fields.len()).next_multiple_of(8) - 16, 0);
    fields.extend([200, signature.len() as u8]);
    fields.extend(signature.as_bytes());
    fields.push(0);
    fields.resize((16 + fields.len()).next_multiple_of(4) - 16, 0);
    fields.extend((1_000_000u32).to_le_bytes());
    fields.resize(fields.len() + 1_000_000, 0);

    let mut patched = frame[..16].to_vec();
    patched[12..16].copy_from_slice(&(fields.len() as u32).to_le_bytes());
    patched.extend(&fields);
    patched.resize(patched.len().next_multiple_of(8), 0);
    patched.extend(&frame[body_start..]);
    frame = patched;

    let peak = peak_decoding(&frame, false);
    println!("unknown header field peak {peak}");
    assert!(peak < PEAK_LIMIT, "header peak {peak}");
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
    assert!(Message::decode_packed(&byte_array_frame((32 << 20) + 32)).is_err());

    let mut message = sample();
    message.body = vec![Value::Bytes(vec![7; 31 << 20]), Value::Bytes(vec![])];
    let frame = message.encode().unwrap();
    assert_eq!(Message::decode_packed(&frame).unwrap().body, message.body);
    message.body.push(Value::Bytes(vec![1; 2 << 20]));
    assert!(Message::decode_packed(&message.encode().unwrap()).is_err());
}
