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
    });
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
