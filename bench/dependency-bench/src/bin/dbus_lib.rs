use dependency_bench::run;
use std::collections::HashMap;
use zbus::message::Message;
use zbus::zvariant::{
    LE, Value,
    serialized::{Context, Data},
};

type Notify<'a> = (
    &'a str,
    u32,
    &'a str,
    &'a str,
    &'a str,
    Vec<&'a str>,
    HashMap<&'a str, Value<'a>>,
    i32,
);

fn main() {
    let mut hints = HashMap::new();
    hints.insert("urgency", Value::U8(1));
    hints.insert("category", Value::from("device"));
    let body: Notify = (
        "app",
        0,
        "icon",
        "Summary text",
        "Body text of the notification",
        vec!["default", "Open"],
        hints,
        5000,
    );
    let notify = || {
        Message::method_call("/org/freedesktop/Notifications", "Notify")
            .destination("org.freedesktop.Notifications")
            .interface("org.freedesktop.Notifications")
            .build(&body)
            .unwrap()
    };
    let all: HashMap<String, Value> = (0..50u32)
        .map(|i| {
            (
                format!("Property{i}"),
                match i % 3 {
                    0 => Value::from("some string value"),
                    1 => Value::U32(i),
                    _ => Value::Bool(true),
                },
            )
        })
        .collect();
    let getall = || {
        Message::method_call("/o", "GetAll")
            .destination("org.test")
            .interface("org.test.I")
            .build(&all)
            .unwrap()
    };
    run("lib zbus-6.6.0 dbus-encode-notify-x10000", || {
        (0..10_000).map(|_| notify().data().len()).sum::<usize>()
    });
    run("lib zbus-6.6.0 dbus-encode-getall50-x10000", || {
        (0..10_000).map(|_| getall().data().len()).sum::<usize>()
    });
    let (nb, gb) = (notify().data().to_vec(), getall().data().to_vec());
    let ctx = Context::new(LE, 0);
    // SAFETY: bytes come from zbus's own serializer above.
    let decode =
        |bytes: &[u8]| unsafe { Message::from_bytes(Data::new(bytes.to_vec(), ctx)).unwrap() };
    run("lib zbus-6.6.0 dbus-decode-notify-x10000", || {
        (0..10_000)
            .map(|_| {
                let m = decode(&nb);
                m.body().deserialize::<Notify>().unwrap().1 as usize
            })
            .sum::<usize>()
    });
    run("lib zbus-6.6.0 dbus-decode-getall50-x10000", || {
        (0..10_000)
            .map(|_| {
                let m = decode(&gb);
                m.body()
                    .deserialize::<HashMap<String, Value>>()
                    .unwrap()
                    .len()
            })
            .sum::<usize>()
    });
}
