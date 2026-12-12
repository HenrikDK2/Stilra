//! An MPRIS player moves from a seekable recording to a live stream in the open popover.
use stilra_dbus::{Kind, Message, Value, testing::TestBus};
use stilra_journey::panel::{Events, click, panel_control};
use stilra_journey::{BUTTON_LEFT, Clock, Journey, Meta, Options, Pixels};

#[path = "../examples/panel-fixtures/wire.rs"]
mod wire;
use wire::{changed, path, props, string, strings};

const MEDIA: Meta = Meta {
    name: "panel_media",
    risk: "the media card seeks the wrong recording or leaves track controls on a live stream",
    doc: "docs/behavior/behavior-panel.md#dashboard-and-system-popovers",
    paths: &[
        "packages/panel/panel",
        "packages/panel/panel-media",
        "libs/services/mpris",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "media controls from the panel dashboard journey",
};

const DURATION_US: i64 = 240_000_000;
const OBJECT: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

fn properties(live: bool) -> Vec<(&'static str, Value)> {
    let title = if live {
        "Live at the observatory"
    } else {
        "A night under the stars"
    };
    let mut track = vec![
        ("xesam:title", string(title)),
        ("xesam:artist", strings(&["The Overtones"])),
        (
            "mpris:trackid",
            path(if live { "/live" } else { "/concert" }),
        ),
    ];
    if !live {
        track.push(("mpris:length", Value::I64(DURATION_US)));
    }
    vec![
        ("Metadata", props(track)),
        (
            "PlaybackStatus",
            string(if live { "Playing" } else { "Paused" }),
        ),
        ("Position", Value::I64(60_000_000)),
        ("CanControl", Value::Bool(true)),
        ("CanPlay", Value::Bool(true)),
        ("CanPause", Value::Bool(true)),
        ("CanSeek", Value::Bool(!live)),
        ("CanGoPrevious", Value::Bool(!live)),
        ("CanGoNext", Value::Bool(!live)),
    ]
}

fn serve(bus: &TestBus) -> Events<Message> {
    let mut host = bus.peer();
    let serial = host
        .bus
        .request_name("org.mpris.MediaPlayer2.Concert", 0)
        .unwrap();
    host.reply(serial);

    Events::forward(move || {
        loop {
            let msg = host.receive(|msg| msg.kind == Kind::Call);
            if msg.member.as_deref() == Some("GetAll") {
                let fields = if msg.body == [string(PLAYER)] {
                    props(properties(false))
                } else {
                    wire::dictionary("a{sv}", [])
                };
                host.bus.send(msg.reply(vec![fields])).unwrap();
                continue;
            }
            host.bus.send(msg.reply(vec![])).unwrap();
            let event = match msg.member.as_deref() {
                Some("Next") => changed(OBJECT, PLAYER, properties(true)),
                Some("SetPosition") => {
                    Message::signal(OBJECT, PLAYER, "Seeked", vec![msg.body[1].clone()])
                }
                _ => return msg,
            };
            host.bus.send(event).unwrap();
            return msg;
        }
    })
}

fn accent(frame: &stilra_journey::Frame, rect: [i32; 4]) -> usize {
    frame
        .pixels(rect)
        .filter(|&(_, _, [r, g, b]): &(i32, i32, [u8; 3])| r > 165 && g > 80 && b < 110)
        .count()
}

#[test]
fn panel_media() {
    let options = Options {
        config: panel_control(),
        ..Options::default()
    };
    stilra_journey::run(&MEDIA, options, |journey: &mut Journey| {
        let bus = TestBus::start().expect("private session bus");
        let mut events = serve(&bus);
        journey.launch_env(
            env!("CARGO_BIN_EXE_panel"),
            &[],
            &[("DBUS_SESSION_BUS_ADDRESS", bus.address())],
        );
        journey.until("the panel", |j| j.layer("panel").is_some());
        journey.until_frame("the player on the rail", |frame| {
            frame
                .pixels([24, 676, 24, 24])
                .filter(|&(_, _, [r, _, _]): &(i32, i32, [u8; 3])| r > 150)
                .count()
                > 15
        });
        click(journey, (36, 688), BUTTON_LEFT);
        let timeline = [160, 726, 228, 8];
        journey.until_frame("a recording at one quarter", |frame| {
            (150..280).contains(&accent(frame, timeline))
        });
        journey.shot("recording");

        let [left, top, width, height] = timeline;
        click(
            journey,
            (left + 3 * width / 4, top + height / 2),
            BUTTON_LEFT,
        );
        let seek = events.until(journey, "an absolute seek", |m| {
            m.member.as_deref() == Some("SetPosition")
        });
        let [track, Value::I64(at)] = seek.body.as_slice() else {
            panic!("unexpected SetPosition body {:?}", seek.body);
        };
        assert_eq!(track, &path("/concert"));
        assert!((0..DURATION_US).contains(at));
        // Normalizing an absolute device coordinate and flooring the local
        // pointer can land on the preceding native column.
        let expected = 3 * DURATION_US / 4;
        let column_us = (DURATION_US + i64::from(width) - 1) / i64::from(width);
        assert!(
            (expected - column_us..=expected).contains(at),
            "seeked to {at} µs"
        );
        journey.until_frame("the updated position", |frame| {
            accent(frame, timeline) > 600
        });
        journey.shot("seek");

        click(journey, (440, 690), BUTTON_LEFT);
        events.until(journey, "the next recording", |m| {
            m.member.as_deref() == Some("Next")
        });
        journey.until_frame("a single pause button and no timeline", |frame| {
            accent(frame, timeline) == 0 && accent(frame, [424, 674, 32, 32]) > 400
        });
        journey.shot("live");
        click(journey, (440, 690), BUTTON_LEFT);
        events.until(journey, "pause in the former Next space", |m| {
            m.member.as_deref() == Some("PlayPause")
        });
    });
}

stilra_journey::catalog!(MEDIA);
