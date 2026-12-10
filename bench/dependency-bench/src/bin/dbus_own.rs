use dependency_bench::run;
use stilra_dbus::{Message, Type, Value};

fn s(x: &str) -> Value {
    Value::String(x.into())
}

fn notify() -> Message {
    let hints = Value::dict_sv([
        ("urgency".to_string(), Value::Byte(1)),
        ("category".to_string(), s("device")),
    ]);
    let actions = Value::Array(
        Type::parse("s").unwrap().remove(0),
        vec![s("default"), s("Open")],
    );
    let mut m = Message::call(
        "org.freedesktop.Notifications",
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
        "Notify",
        vec![
            s("app"),
            Value::U32(0),
            s("icon"),
            s("Summary text"),
            s("Body text of the notification"),
            actions,
            hints,
            Value::I32(5000),
        ],
    );
    m.serial = 1;
    m
}

fn get_all() -> Message {
    let items: Vec<(String, Value)> = (0..50)
        .map(|i| {
            (
                format!("Property{i}"),
                match i % 3 {
                    0 => s("some string value"),
                    1 => Value::U32(i),
                    _ => Value::Bool(true),
                },
            )
        })
        .collect();
    let mut m = Message::call("org.test", "/o", "org.test.I", "GetAll", vec![])
        .reply(vec![Value::dict_sv(items)]);
    m.serial = 2;
    m.reply_serial = Some(1);
    m
}

fn main() {
    let (n, g) = (notify(), get_all());
    run("own dbus-encode-notify-x10000", || {
        (0..10_000)
            .map(|_| n.encode().unwrap().len())
            .sum::<usize>()
    });
    run("own dbus-encode-getall50-x10000", || {
        (0..10_000)
            .map(|_| g.encode().unwrap().len())
            .sum::<usize>()
    });
    let (nb, gb) = (n.encode().unwrap(), g.encode().unwrap());
    run("own dbus-decode-notify-x10000", || {
        (0..10_000)
            .map(|_| Message::decode(&nb).unwrap().body.len())
            .sum::<usize>()
    });
    run("own dbus-decode-getall50-x10000", || {
        (0..10_000)
            .map(|_| Message::decode(&gb).unwrap().body.len())
            .sum::<usize>()
    });
}
