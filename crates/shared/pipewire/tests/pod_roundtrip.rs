//! POD builder output decodes back to the same values.

use shared_pipewire::Error;
use shared_pipewire::pod::ids::{buffers, video_format};
use shared_pipewire::pod::ids::{format, media_subtype, media_type, object_type, param, prop_flag};
use shared_pipewire::pod::{Builder, ChoiceKind, Fraction, Id, Pod, Rectangle, Type};

fn encode(write: impl FnOnce(&mut Builder)) -> Vec<u8> {
    let mut buffer = Vec::new();
    let mut builder = Builder::new(&mut buffer);
    write(&mut builder);
    builder.finish().expect("builder error");

    buffer
}

fn ids(pod: Pod) -> Vec<u32> {
    pod.as_choice()
        .expect("choice")
        .values()
        .map(|value| value.as_id().expect("id"))
        .collect()
}

#[test]
fn scalars_round_trip() {
    let bytes = encode(|builder| {
        let fields = builder.push_struct();
        builder.none();
        builder.bool(true);
        builder.id(42);
        builder.int(-7);
        builder.long(i64::MIN);
        builder.float(1.5);
        builder.double(-2.25);
        builder.string("node.name");
        builder.string("");
        builder.bytes(&[1, 2, 3]);
        builder.rectangle(Rectangle {
            width: 5120,
            height: 1440,
        });
        builder.fraction(Fraction { num: 120, denom: 1 });
        builder.fd(3);
        builder.pop(fields);
    });

    let mut fields = Pod::parse(&bytes).unwrap().as_struct().unwrap();

    assert!(fields.next_pod().unwrap().is_none());
    assert_eq!(fields.next_bool(), Ok(true));
    assert_eq!(fields.next_id(), Ok(42));
    assert_eq!(fields.next_int(), Ok(-7));
    assert_eq!(fields.next_long(), Ok(i64::MIN));
    assert_eq!(fields.next_pod().unwrap().as_float(), Ok(1.5));
    assert_eq!(fields.next_pod().unwrap().as_double(), Ok(-2.25));
    assert_eq!(fields.next_string(), Ok("node.name"));
    assert_eq!(fields.next_opt_string(), Ok(Some("")));
    assert_eq!(fields.next_bytes(), Ok(&[1u8, 2, 3][..]));
    assert_eq!(fields.next_rectangle().unwrap().width, 5120);
    assert_eq!(fields.next_fraction(), Ok(Fraction { num: 120, denom: 1 }));
    assert_eq!(fields.next_fd(), Ok(3));
    assert!(fields.is_empty());
    assert_eq!(
        fields.next_int(),
        Err(Error::Malformed("missing struct field"))
    );
}

#[test]
fn typed_access_rejects_other_types() {
    let bytes = encode(|builder| builder.int(1));
    let pod = Pod::parse(&bytes).unwrap();

    assert_eq!(pod.as_id(), Err(Error::UnexpectedType));
    assert_eq!(pod.as_long(), Err(Error::UnexpectedType));
    assert_eq!(pod.as_string(), Err(Error::UnexpectedType));
    assert!(pod.as_struct().is_err());
    assert!(pod.as_object().is_err());
    assert!(pod.as_array().is_err());
    assert!(pod.as_choice().is_err());
}

#[test]
fn arrays_and_choices_round_trip() {
    let bytes = encode(|builder| {
        let fields = builder.push_struct();
        builder.array(&[Id(1), Id(2), Id(3)]);
        builder.array::<i64>(&[]);
        builder.choice_range(1.0f32, 0.0, 2.0);
        builder.choice_step(10i32, 0, 100, 5);
        builder.choice_enum(Id(8), &[Id(8), Id(12)]);
        builder.choice_flags(1 << 3);
        builder.choice(ChoiceKind::None, 0, &[2.5f64]);
        builder.pop(fields);
    });

    let mut fields = Pod::parse(&bytes).unwrap().as_struct().unwrap();

    let array = fields.next_array().unwrap();
    assert_eq!(array.value_type(), Type::Id);
    assert_eq!(array.len(), 3);
    let values: Vec<u32> = array.values().map(|pod| pod.as_id().unwrap()).collect();
    assert_eq!(values, [1, 2, 3]);
    assert!(fields.next_array().unwrap().is_empty());

    let range = fields.next_choice().unwrap();
    assert_eq!(range.kind(), ChoiceKind::Range);
    let floats: Vec<f32> = range.values().map(|pod| pod.as_float().unwrap()).collect();
    assert_eq!(floats, [1.0, 0.0, 2.0]);

    let step = fields.next_choice().unwrap();
    assert_eq!(step.kind(), ChoiceKind::Step);
    assert_eq!(step.values().len(), 4);

    assert_eq!(ids(fields.next_pod().unwrap()), [8, 8, 12]);

    let flags = fields.next_choice().unwrap();
    assert_eq!(flags.kind(), ChoiceKind::Flags);
    assert_eq!(flags.values().next().unwrap().as_int(), Ok(8));

    let fixed = fields.next_choice().unwrap();
    assert_eq!(fixed.value_type(), Type::Double);
    assert_eq!(fixed.values().next().unwrap().as_double(), Ok(2.5));
}

/// The MemFd/DmaBuf EnumFormat shape from the screen sharing design.
fn video_enum_format(builder: &mut Builder) {
    let object = builder.push_object(object_type::FORMAT, param::ENUM_FORMAT);
    builder.prop(format::MEDIA_TYPE, 0);
    builder.id(media_type::VIDEO);
    builder.prop(format::MEDIA_SUBTYPE, 0);
    builder.id(media_subtype::RAW);
    builder.prop(format::VIDEO_FORMAT, 0);
    builder.choice_enum(
        Id(video_format::BGRX),
        &[Id(video_format::BGRX), Id(video_format::BGRA)],
    );
    builder.prop(
        format::VIDEO_MODIFIER,
        prop_flag::MANDATORY | prop_flag::DONT_FIXATE,
    );
    builder.choice_enum(0i64, &[0i64]);
    builder.prop(format::VIDEO_SIZE, 0);
    let one = Rectangle {
        width: 1,
        height: 1,
    };

    let max = Rectangle {
        width: 5120,
        height: 1440,
    };

    builder.choice_range(max, one, max);
    builder.prop(format::VIDEO_FRAMERATE, 0);
    builder.fraction(Fraction { num: 0, denom: 1 });
    builder.prop(format::VIDEO_MAX_FRAMERATE, 0);
    let fps = |num| Fraction { num, denom: 1 };
    builder.choice_range(fps(120), fps(1), fps(120));
    builder.pop(object);
}

#[test]
fn video_enum_format_round_trips() {
    let bytes = encode(video_enum_format);
    let object = Pod::parse(&bytes).unwrap().as_object().unwrap();

    assert_eq!(object.object_type(), object_type::FORMAT);
    assert_eq!(object.id(), param::ENUM_FORMAT);
    assert_eq!(object.props().count(), 7);

    let media = object.find(format::MEDIA_TYPE).unwrap();
    assert_eq!(media.value.as_id(), Ok(media_type::VIDEO));

    let formats = object.find(format::VIDEO_FORMAT).unwrap();
    assert_eq!(ids(formats.value), [8, 8, 12]);

    let modifier = object.find(format::VIDEO_MODIFIER).unwrap();
    assert_eq!(
        modifier.flags,
        prop_flag::MANDATORY | prop_flag::DONT_FIXATE
    );
    let modifiers = modifier.value.as_choice().unwrap();
    assert_eq!(modifiers.value_type(), Type::Long);
    assert_eq!(modifiers.values().next().unwrap().as_long(), Ok(0));

    let size = object
        .find(format::VIDEO_SIZE)
        .unwrap()
        .value
        .as_choice()
        .unwrap();
    let sizes: Vec<Rectangle> = size
        .values()
        .map(|pod| pod.as_rectangle().unwrap())
        .collect();
    assert_eq!(
        sizes[1],
        Rectangle {
            width: 1,
            height: 1
        }
    );
    assert_eq!(sizes[2].height, 1440);

    let rate = object.find(format::VIDEO_FRAMERATE).unwrap();
    assert_eq!(rate.value.as_fraction(), Ok(Fraction { num: 0, denom: 1 }));
    assert!(object.find(format::VIDEO_MAX_FRAMERATE).is_some());
    assert!(object.find(0x7777).is_none());
}

#[test]
fn copied_pod_is_byte_identical() {
    let original = encode(video_enum_format);
    let pod = Pod::parse(&original).unwrap();
    let copy = encode(|builder| builder.pod(pod));

    assert_eq!(copy, original);
}

#[test]
fn nested_containers_round_trip() {
    let bytes = encode(|builder| {
        let outer = builder.push_struct();
        builder.int(2);
        let inner = builder.push_struct();
        let object = builder.push_object(object_type::PARAM_BUFFERS, param::BUFFERS);
        builder.prop(buffers::BUFFERS, 0);
        builder.choice_range(4i32, 2, 8);
        builder.prop(buffers::DATA_TYPE, 0);
        builder.choice_flags(1 << 2);
        builder.pop(object);
        builder.string("tail");
        builder.pop(inner);
        builder.pop(outer);
    });

    let (pod, rest) = Pod::parse_prefix(&bytes).unwrap();
    assert!(rest.is_empty());

    let mut outer = pod.as_struct().unwrap();
    assert_eq!(outer.next_int(), Ok(2));

    let mut inner = outer.next_struct().unwrap();
    let object = inner.next_object().unwrap();
    let data_type = object
        .find(buffers::DATA_TYPE)
        .unwrap()
        .value
        .as_choice()
        .unwrap();
    assert_eq!(data_type.kind(), ChoiceKind::Flags);
    assert_eq!(inner.next_string(), Ok("tail"));
    assert!(outer.next().is_none());
}

#[test]
fn parse_prefix_returns_following_pod() {
    let bytes = encode(|builder| {
        builder.string("abc");
        builder.int(9);
    });

    let (first, rest) = Pod::parse_prefix(&bytes).unwrap();
    assert_eq!(first.as_string(), Ok("abc"));
    assert_eq!(Pod::parse(rest).unwrap().as_int(), Ok(9));
    assert_eq!(
        Pod::parse(&bytes),
        Err(Error::Malformed("trailing bytes after pod"))
    );
}
