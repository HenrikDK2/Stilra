//! Time decoded property updates after discovery on a private session bus.

use std::hint::black_box;
use std::thread;
use std::time::Instant;
use stilra_dbus::testing::TestBus;
use stilra_dbus::{Kind, Message, Type, Value};
use stilra_mpris::Players;

const NAME: &str = "org.mpris.MediaPlayer2.Benchmark";
const PATH: &str = "/org/mpris/MediaPlayer2";
const INTERFACE: &str = "org.mpris.MediaPlayer2.Player";
const EVENTS_PER_SAMPLE: u128 = 4096;

fn properties(title: &str) -> Value {
    let artists = ["First artist", "Second artist"].map(string).to_vec();
    let metadata = dictionary([
        ("xesam:title", string(title)),
        ("xesam:artist", Value::Array(Type::Basic('s'), artists)),
        ("mpris:artUrl", string("file:///tmp/cover.png")),
        ("mpris:length", Value::I64(180_000_000)),
        ("mpris:trackid", Value::Path("/track/1".into())),
    ]);

    dictionary([
        ("Metadata", metadata),
        ("PlaybackStatus", string("Playing")),
        ("Rate", Value::Double(1.0)),
    ])
}

fn dictionary<const FIELDS: usize>(entries: [(&str, Value); FIELDS]) -> Value {
    Value::dict_sv(entries.map(|(key, value)| (key.to_owned(), value)))
}

fn string(value: &str) -> Value {
    Value::String(value.to_owned())
}

fn main() {
    let mut args = std::env::args().skip(1);
    let workload = args.next().expect("mpris-events <repeat|change> <samples>");
    let samples: usize = args.next().expect("sample count").parse().unwrap();
    assert!(matches!(workload.as_str(), "repeat" | "change"));

    let bus = TestBus::start().expect("private session bus");
    let mut publisher = bus.peer();
    let request = publisher.bus.request_name(NAME, 4).unwrap();
    assert_eq!(publisher.reply(request).body, [Value::U32(1)]);
    let mut watcher = bus.peer();
    let mut players = Players::attach(&mut watcher.bus).unwrap();

    thread::scope(|scope| {
        scope.spawn(|| {
            let request = publisher.receive(|message| {
                message.kind == Kind::Call && message.member.as_deref() == Some("GetAll")
            });
            publisher
                .bus
                .send(request.reply(vec![properties("Original title")]))
                .unwrap();
        });

        while players.all().next().is_none() {
            let message = watcher.receive(|_| true);
            players.dispatch(&mut watcher.bus, &message).unwrap();
        }
    });

    let mut messages = ["First title", "Second title"].map(|title| {
        publisher
            .bus
            .send(Message::signal(
                PATH,
                "org.freedesktop.DBus.Properties",
                "PropertiesChanged",
                vec![
                    string(INTERFACE),
                    properties(title),
                    Value::Array(Type::Basic('s'), vec![]),
                ],
            ))
            .unwrap();

        watcher.receive(|message| message.member.as_deref() == Some("PropertiesChanged"))
    });

    let expected = if workload == "repeat" {
        messages[1] = messages[0].clone();
        "First title"
    } else {
        "Second title"
    };

    for _ in 0..samples {
        let started = Instant::now();

        for _ in 0..EVENTS_PER_SAMPLE / 2 {
            for message in &messages {
                black_box(players.dispatch(&mut watcher.bus, black_box(message))).unwrap();
            }
        }

        println!("{}", started.elapsed().as_nanos() / EVENTS_PER_SAMPLE);
        assert_eq!(players.all().next().unwrap().title, expected);
    }
}
