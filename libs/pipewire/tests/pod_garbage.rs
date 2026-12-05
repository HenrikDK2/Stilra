//! Malformed POD input fails closed: errors, never panics.

use stilra_pipewire::Error;
use stilra_pipewire::pod::ids::{format, object_type, param, prop_flag};
use stilra_pipewire::pod::{Builder, Fraction, Id, MAX_DEPTH, Pod, Rectangle, Type};

/// A valid pod exercising every container kind.
fn sample() -> Vec<u8> {
    let mut buffer = Vec::new();
    let mut builder = Builder::new(&mut buffer);
    let fields = builder.push_struct();
    builder.string("client-node");
    builder.dict_fields([("node.name", "wm-share-1")]);
    let object = builder.push_object(object_type::FORMAT, param::ENUM_FORMAT);
    builder.prop(format::VIDEO_FORMAT, 0);
    builder.choice_enum(Id(8), &[Id(8), Id(12)]);
    builder.prop(format::VIDEO_MODIFIER, prop_flag::MANDATORY);
    builder.array(&[0i64, 1, 2]);
    builder.prop(format::VIDEO_SIZE, 0);
    let size = Rectangle {
        width: 64,
        height: 32,
    };

    builder.choice_range(size, size, size);
    builder.pop(object);
    builder.fraction(Fraction { num: 1, denom: 2 });
    builder.fd(-1);
    builder.bytes(&[9; 5]);
    builder.pop(fields);
    builder.finish().unwrap();

    buffer
}

/// Touches every accessor and iterator below `pod`.
fn walk(pod: Pod, visited: &mut usize) {
    *visited += 1;

    let _ = (pod.as_bool(), pod.as_id(), pod.as_int(), pod.as_long());
    let _ = (pod.as_float(), pod.as_double(), pod.as_fd());
    let _ = (pod.as_rectangle(), pod.as_fraction(), pod.as_bytes());
    let _ = pod.as_string();

    if let Ok(mut fields) = pod.as_struct() {
        let _ = fields.clone().next_dict().map(|dict| dict.iter().count());
        let _ = fields.clone().next_opt_string();
        fields.by_ref().for_each(|child| walk(child, visited));
    }

    if let Ok(object) = pod.as_object() {
        let _ = object.find(format::VIDEO_SIZE);
        object.props().for_each(|prop| walk(prop.value, visited));
    }

    if let Ok(array) = pod.as_array() {
        array.values().for_each(|element| walk(element, visited));
    }

    if let Ok(choice) = pod.as_choice() {
        choice.values().for_each(|value| walk(value, visited));
    }
}

fn header(size: u32, pod_type: u32) -> Vec<u8> {
    let mut bytes = size.to_le_bytes().to_vec();
    bytes.extend_from_slice(&pod_type.to_le_bytes());

    bytes
}

#[test]
fn sample_walks_whole_tree() {
    let bytes = sample();
    let mut visited = 0;
    walk(Pod::parse(&bytes).unwrap(), &mut visited);

    assert!(visited > 15, "visited {visited}");
}

#[test]
fn every_truncation_fails() {
    let bytes = sample();

    for length in 0..bytes.len() {
        assert!(Pod::parse(&bytes[..length]).is_err(), "length {length}");
    }
}

#[test]
fn oversized_size_fields_fail() {
    let mut bytes = header(u32::MAX, Type::Bytes.raw());
    bytes.extend_from_slice(&[0; 8]);
    assert_eq!(Pod::parse(&bytes), Err(Error::TooLarge));

    let mut bytes = header(9, Type::Bytes.raw());
    bytes.extend_from_slice(&[0; 8]);
    assert_eq!(Pod::parse(&bytes), Err(Error::Truncated));

    let mut bytes = sample();
    let child_size = 8 + 12 + 8;
    bytes[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(Pod::parse(&bytes), Err(Error::TooLarge));
    bytes[8..12].copy_from_slice(&(child_size as u32 + 1000).to_le_bytes());
    assert_eq!(Pod::parse(&bytes), Err(Error::Truncated));
}

#[test]
fn fixed_size_mismatch_fails() {
    for (pod_type, size) in [
        (Type::Int, 8),
        (Type::Long, 4),
        (Type::Id, 0),
        (Type::None, 4),
    ] {
        let mut bytes = header(size, pod_type.raw());
        bytes.extend_from_slice(&[0; 8]);
        let result = Pod::parse(&bytes[..8 + size as usize]);

        assert_eq!(
            result,
            Err(Error::Malformed("pod size does not match type"))
        );
    }
}

#[test]
fn unknown_and_unsupported_types_fail() {
    for pod_type in [0, 12, 16, 17, 20, 0x40003] {
        let bytes = header(0, pod_type);

        assert!(Pod::parse(&bytes).is_err(), "type {pod_type}");
    }
}

#[test]
fn depth_bomb_fails() {
    let nested = |levels: usize| {
        let mut buffer = Vec::new();
        let mut builder = Builder::new(&mut buffer);
        let frames: Vec<_> = (0..levels).map(|_| builder.push_struct()).collect();
        frames
            .into_iter()
            .rev()
            .for_each(|frame| builder.pop(frame));
        let _ = builder.finish();

        buffer
    };

    assert!(Pod::parse(&nested(MAX_DEPTH)).is_ok());
    assert_eq!(Pod::parse(&nested(MAX_DEPTH + 1)), Err(Error::TooDeep));
    assert_eq!(Pod::parse(&nested(5000)), Err(Error::TooDeep));
}

#[test]
fn bad_strings_fail() {
    let mut bytes = header(2, Type::String.raw());
    bytes.extend_from_slice(b"hi\0\0\0\0\0\0");
    assert_eq!(
        Pod::parse(&bytes[..10]),
        Err(Error::Malformed("string not NUL-terminated"))
    );

    let mut bytes = header(0, Type::String.raw());
    assert!(Pod::parse(&bytes).is_err());

    bytes = header(3, Type::String.raw());
    bytes.extend_from_slice(&[0xff, 0xfe, 0, 0, 0, 0, 0, 0]);
    let pod = Pod::parse(&bytes).unwrap();
    assert_eq!(pod.as_string(), Err(Error::Malformed("string not UTF-8")));
}

#[test]
fn zero_size_elements_fail() {
    for child_type in [Type::Int.raw(), Type::None.raw()] {
        let mut bytes = header(8 + 4096, Type::Array.raw());
        bytes.extend_from_slice(&header(0, child_type));
        bytes.extend_from_slice(&[0; 4096]);

        assert!(Pod::parse(&bytes).is_err(), "child type {child_type}");
    }

    let mut empty = header(8, Type::Array.raw());
    empty.extend_from_slice(&header(0, Type::None.raw()));
    assert_eq!(Pod::parse(&empty).unwrap().as_array().unwrap().len(), 0);
}

#[test]
fn bad_elements_fail() {
    let choice = |kind: u32, child_size: u32, child_type: u32, values: usize| {
        let mut bytes = header(16 + values as u32, Type::Choice.raw());
        bytes.extend_from_slice(&kind.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&header(child_size, child_type));
        bytes.extend_from_slice(&vec![0; values.next_multiple_of(8)]);

        Pod::parse(&bytes).map(|_| ())
    };

    assert!(choice(1, 8, Type::Rectangle.raw(), 24).is_ok());
    assert!(choice(1, 4, Type::Rectangle.raw(), 24).is_err());
    assert!(choice(1, 8, Type::Rectangle.raw(), 20).is_err());
    assert!(choice(9, 8, Type::Rectangle.raw(), 24).is_err());
    assert!(choice(1, 8, Type::Struct.raw(), 24).is_err());
    assert!(choice(1, 8, Type::String.raw(), 24).is_err());
}

#[test]
fn object_without_body_fails() {
    let mut bytes = header(4, Type::Object.raw());
    bytes.extend_from_slice(&[0; 8]);
    assert!(Pod::parse(&bytes[..12]).is_err());

    let mut bytes = header(12, Type::Object.raw());
    bytes.extend_from_slice(&[0; 16]);
    assert_eq!(Pod::parse(&bytes[..20]), Err(Error::Truncated));
}

/// Deterministic xorshift64 generator.
struct XorShift(u64);

impl XorShift {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;

        self.0
    }

    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }
}

#[test]
fn random_mutations_never_panic() {
    let original = sample();
    let mut random = XorShift(0x9e37_79b9_7f4a_7c15);
    let mut accepted = 0;

    for _ in 0..20_000 {
        let mut bytes = original.clone();

        for _ in 0..=random.below(4) {
            let index = random.below(bytes.len());
            bytes[index] = random.next() as u8;
        }

        let length = bytes.len() - random.below(9);

        if let Ok(pod) = Pod::parse(&bytes[..length]) {
            accepted += 1;
            walk(pod, &mut 0);
        }
    }

    assert!(accepted > 0);
}

#[test]
fn random_bytes_never_panic() {
    let mut random = XorShift(0x2545_f491_4f6c_dd1d);

    for _ in 0..20_000 {
        let length = random.below(96);
        let mut bytes: Vec<u8> = (0..length).map(|_| random.next() as u8).collect();

        // Bias toward plausible headers so validation reaches deeper code.
        if length >= 8 {
            bytes[0..4].copy_from_slice(&(random.below(length) as u32).to_le_bytes());
            bytes[4..8].copy_from_slice(&(random.below(21) as u32).to_le_bytes());
        }

        if let Ok((pod, _rest)) = Pod::parse_prefix(&bytes) {
            walk(pod, &mut 0);
        }
    }
}
