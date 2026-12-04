//! Byte-exact encodings computed by hand from `spa/pod/pod.h`, plus dict
//! and builder error handling.

use shared_pipewire::Error;
use shared_pipewire::pod::ids::{format, media_type, object_type, param};
use shared_pipewire::pod::{Builder, Id, MAX_DEPTH, MAX_POD_SIZE, Pod, Rectangle};

fn encode(write: impl FnOnce(&mut Builder)) -> Vec<u8> {
    let mut buffer = Vec::new();
    let mut builder = Builder::new(&mut buffer);
    write(&mut builder);
    builder.finish().expect("builder error");

    buffer
}

/// Parses hex digits, ignoring whitespace.
fn hex(text: &str) -> Vec<u8> {
    let digits: Vec<u8> = text
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();

    digits
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

#[test]
fn int_golden() {
    let expected = hex("04000000 04000000 07000000 00000000");

    assert_eq!(encode(|builder| builder.int(7)), expected);
    assert_eq!(Pod::parse(&expected).unwrap().as_int(), Ok(7));
}

#[test]
fn string_golden() {
    let expected = hex("03000000 08000000 68690000 00000000");

    assert_eq!(encode(|builder| builder.string("hi")), expected);
}

#[test]
fn struct_golden() {
    let expected = hex("20000000 0e000000
         04000000 04000000 01000000 00000000
         08000000 05000000 02000000 00000000");

    let bytes = encode(|builder| {
        let fields = builder.push_struct();
        builder.int(1);
        builder.long(2);
        builder.pop(fields);
    });

    assert_eq!(bytes, expected);
}

#[test]
fn array_golden() {
    let expected = hex("14000000 0d000000 04000000 03000000
         07000000 08000000 0b000000 00000000");

    assert_eq!(
        encode(|builder| builder.array(&[Id(7), Id(8), Id(11)])),
        expected
    );
}

#[test]
fn choice_range_rectangle_golden() {
    let expected = hex("28000000 13000000 01000000 00000000 08000000 0a000000
         80070000 38040000 01000000 01000000 00100000 00100000");

    let rectangle = |width, height| Rectangle { width, height };
    let bytes = encode(|builder| {
        builder.choice_range(
            rectangle(1920, 1080),
            rectangle(1, 1),
            rectangle(4096, 4096),
        );
    });

    assert_eq!(bytes, expected);
}

/// `enum spa_type` object block in `spa/include/spa/utils/type.h`.
#[test]
fn object_type_ids_follow_spa_enum() {
    let enum_order = [
        object_type::PROP_INFO,
        object_type::PROPS,
        object_type::FORMAT,
        object_type::PARAM_BUFFERS,
        object_type::PARAM_META,
        object_type::PARAM_IO,
        object_type::PARAM_PROFILE,
        object_type::PARAM_PORT_CONFIG,
        object_type::PARAM_ROUTE,
        object_type::PROFILER,
        object_type::PARAM_LATENCY,
        object_type::PARAM_PROCESS_LATENCY,
        object_type::PARAM_TAG,
    ];

    for (index, id) in enum_order.into_iter().enumerate() {
        assert_eq!(id, 0x40001 + index as u32);
    }

    assert_eq!(object_type::PARAM_LATENCY, 0x4000b);
    assert_eq!(object_type::PARAM_TAG, 0x4000d);
}

#[test]
fn object_golden() {
    let expected = hex("20000000 0f000000 03000400 03000000
         01000000 00000000 04000000 03000000 02000000 00000000");

    let bytes = encode(|builder| {
        let object = builder.push_object(object_type::FORMAT, param::ENUM_FORMAT);
        builder.prop(format::MEDIA_TYPE, 0);
        builder.id(media_type::VIDEO);
        builder.pop(object);
    });

    assert_eq!(bytes, expected);
}

#[test]
fn wrapped_dict_golden() {
    let expected = hex("30000000 0e000000
         04000000 04000000 01000000 00000000
         02000000 08000000 61000000 00000000
         02000000 08000000 62000000 00000000");

    let bytes = encode(|builder| builder.dict([("a", "b")]));
    assert_eq!(bytes, expected);

    let dict = Pod::parse(&bytes)
        .unwrap()
        .as_struct()
        .unwrap()
        .next_dict()
        .unwrap();
    assert_eq!(dict.get("a"), Some("b"));
}

#[test]
fn inline_dict_round_trips() {
    let items = [("media.class", "Video/Source"), ("node.driver", "true")];
    let bytes = encode(|builder| {
        let fields = builder.push_struct();
        builder.id(5);
        builder.dict_fields(items);
        builder.none();
        builder.pop(fields);
    });

    let mut fields = Pod::parse(&bytes).unwrap().as_struct().unwrap();
    assert_eq!(fields.next_id(), Ok(5));

    let dict = fields.next_dict().unwrap();
    assert_eq!(dict.len(), 2);
    assert_eq!(dict.iter().collect::<Vec<_>>(), items);
    assert_eq!(dict.get("node.driver"), Some("true"));
    assert_eq!(dict.get("missing"), None);
    assert!(fields.next_pod().unwrap().is_none());
}

#[test]
fn dict_with_bad_count_fails() {
    for count in [-1, 1025, i32::MAX, 2] {
        let bytes = encode(|builder| {
            let fields = builder.push_struct();
            builder.int(count);
            builder.string("only-key");
            builder.pop(fields);
        });

        let mut fields = Pod::parse(&bytes).unwrap().as_struct().unwrap();
        assert!(fields.next_dict().is_err(), "count {count}");
    }
}

#[test]
fn builder_reports_misuse() {
    let mut buffer = Vec::new();
    let mut builder = Builder::new(&mut buffer);
    let _open = builder.push_struct();
    assert_eq!(builder.finish(), Err(Error::State("unclosed pod frame")));

    let mut builder = Builder::new(&mut buffer);
    let outer = builder.push_struct();
    let inner = builder.push_struct();
    builder.pop(outer);
    builder.pop(inner);
    assert!(matches!(builder.finish(), Err(Error::State(_))));

    let mut builder = Builder::new(&mut buffer);
    builder.bytes(&vec![0; MAX_POD_SIZE + 1]);
    assert_eq!(builder.finish(), Err(Error::TooLarge));

    let mut builder = Builder::new(&mut buffer);
    let frames: Vec<_> = (0..=MAX_DEPTH).map(|_| builder.push_struct()).collect();
    frames
        .into_iter()
        .rev()
        .for_each(|frame| builder.pop(frame));
    assert_eq!(builder.finish(), Err(Error::TooDeep));
}

#[test]
fn builder_appends_after_existing_bytes() {
    let mut buffer = vec![0xaa; 16];
    let mut builder = Builder::new(&mut buffer);
    let fields = builder.push_struct();
    builder.int(3);
    builder.pop(fields);
    builder.finish().unwrap();

    let mut fields = Pod::parse(&buffer[16..]).unwrap().as_struct().unwrap();
    assert_eq!(fields.next_int(), Ok(3));
}
