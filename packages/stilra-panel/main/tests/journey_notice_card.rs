//! A notification in the panel's history shows as an entry card: its image, every line of
//! the body, and its action buttons.

use stilra_dbus::testing::ScriptedPeer;
use stilra_dbus::{Type, Value};
use stilra_journey::frame::Rect;
use stilra_journey::notify::{Desk, Note};
use stilra_journey::panel::{click, panel_control};
use stilra_journey::{BUTTON_LEFT, Control, Input, Journey, Meta, Options, Pixels};
use stilra_notifications::Server;

const NOTICE_CARD: Meta = Meta {
    name: "panel_notice_card",
    risk: "the history entry omits the notification image, cuts the body to fewer lines, or \
           shows no action buttons, or overflowing history hides Clear all and blocks scrolling",
    doc: "docs/usage/panel.md#system-controls",
    paths: &["packages/stilra-panel/main", "packages/stilra-panel/media"],
    replaces: "python journey notification_tray.py (entry card; switch alignment not ported)",
    ..Meta::DEFAULT
};

const MAGENTA: [u8; 3] = [255, 0, 255];
const BODY: &str = "First body line\nSecond body line\nThird body line";
const AREA: Rect = [72, 300, 420, 500];

fn bright(frame: &stilra_journey::Frame, area: Rect, over: u8) -> usize {
    frame
        .pixels(area)
        .filter(|&(_, _, [r, g, b]): &(i32, i32, [u8; 3])| r.min(g).min(b) > over)
        .count()
}

fn magenta(frame: &stilra_journey::Frame, area: Rect) -> usize {
    frame
        .pixels(area)
        .filter(|&(_, _, p): &(i32, i32, [u8; 3])| stilra_journey::frame::distance(p, MAGENTA) < 8)
        .count()
}

#[test]
fn panel_notice_card() {
    let options = Options {
        config: panel_control(),
        ..Options::default()
    };

    stilra_journey::run(&NOTICE_CARD, options, |journey: &mut Journey| {
        let mut desk = Desk::start();
        let mut host = ScriptedPeer::connect(desk.address());
        let mut server = Server::attach(&mut host.bus).expect("attach the history server");
        std::thread::spawn(move || {
            loop {
                let Some(message) = host.receive_until_closed(|_| true) else {
                    return;
                };

                if server.dispatch(&mut host.bus, &message).is_err() {
                    return;
                }
            }
        });

        let mut env = desk.env().to_vec();
        env.push(("STILRA_SESSION", "1".to_owned()));
        let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (*k, v.as_str())).collect();
        journey.launch_env(env!("CARGO_BIN_EXE_stilra-panel"), &[], &env);
        journey.until("the panel", |j| j.layer("panel").is_some());

        let pixels = [255, 0, 255, 255]
            .iter()
            .copied()
            .cycle()
            .take(48 * 48 * 4)
            .map(Value::Byte)
            .collect();
        let image = Value::Struct(vec![
            Value::I32(48),
            Value::I32(48),
            Value::I32(48 * 4),
            Value::Bool(true),
            Value::I32(8),
            Value::I32(4),
            Value::Array(Type::Basic('y'), pixels),
        ]);
        desk.notify(
            journey,
            Note::new("Pictured message", BODY)
                .action("default", "Open")
                .action("later", "Later")
                .timeout(0)
                .hint("image-data", image.clone()),
        );
        let before = journey.until_frame("the unread dot on the bell", |f| {
            f.pixels([38, 674, 12, 12])
                .any(|(_, _, [r, g, b]): (i32, i32, [u8; 3])| r > 200 && g > 120 && b < 90)
        });
        click(journey, (36, 688), BUTTON_LEFT);
        journey.until_frame("the history card", |f| {
            stilra_journey::frame::differs(f, &before, AREA, 20)
        });
        journey.frames(30);
        let card = journey.frame();
        journey.shot_frame("card", &card);

        // The image fills its 40 px slot, every body line is painted, and the action
        // button has its own fill.
        assert!(
            magenta(&card, [108, 636, 40, 40]) > 1200,
            "the entry shows no image"
        );

        for (index, line) in BODY.lines().enumerate() {
            let top = 676 + 18 * index as i32;
            assert!(
                bright(&card, [161, top, 120, 16], 100) > 10,
                "body line {} ({line:?}) is not painted",
                index + 1
            );
        }

        let card_fill = card.rgb(300, 751);
        assert!(
            stilra_journey::frame::distance(card.rgb(166, 744), card_fill) > 4,
            "the action button has no fill of its own"
        );
        assert!(
            bright(&card, [170, 744, 40, 16], 150) > 10,
            "the action button has no label"
        );
        overflowing_history(journey, &mut desk, image);
    });
}

fn overflowing_history(journey: &mut Journey, desk: &mut Desk, image: Value) {
    click(journey, (36, 688), BUTTON_LEFT);
    journey.until_frame("the history to close", |f| magenta(f, AREA) == 0);
    for index in 1..=6 {
        desk.notify(
            journey,
            Note::new(&format!("Message {index}"), "Short body"),
        );
    }
    desk.notify(
        journey,
        Note::new("Long message", &"Line of a long body\n".repeat(26)).hint("image-data", image),
    );

    click(journey, (36, 688), BUTTON_LEFT);
    let image_slot = [108, 374, 40, 40];
    let footer = [378, 756, 68, 34];
    let full = journey.until_frame("the newest card at the top of a full history", |f| {
        magenta(f, image_slot) > 1200
    });
    journey.shot_frame("full", &full);
    assert!(bright(&full, footer, 150) > 10, "Clear all is hidden");

    journey.pointer_to(220., 460.);
    journey.input(Input::Wheel { notches: -1 });
    let scrolled = journey.until_frame("the wheel to move past the image", |f| {
        magenta(f, image_slot) == 0
    });
    assert!(
        bright(&scrolled, footer, 150) > 10,
        "Clear all scrolled away"
    );
    journey.shot_frame("scrolled", &scrolled);

    click(journey, (408, 774), BUTTON_LEFT);
    journey.until("Clear all to remove even the offscreen entries", |j| {
        desk.snapshot(j).1.is_empty()
    });
    assert!(
        !desk.snapshot(journey).0,
        "Clear all toggled Do not disturb"
    );
    motion_in_tray(journey, desk);
}

/// Entries arrive, leave one at a time and leave together while the tray stays open. Each
/// motion ends in the same pixels a freshly opened tray shows: no ghost card, no leftover
/// gap and no frame still pending.
fn motion_in_tray(journey: &mut Journey, desk: &mut Desk) {
    let bell = (36, 688);
    journey.pointer_to(36., 688.);
    let empty = journey.frame();
    let ids: Vec<u32> = ["Arrival A", "Arrival B", "Arrival C"]
        .iter()
        .map(|summary| desk.notify(journey, Note::new(summary, "Short body").timeout(0)))
        .collect();

    let three = journey.until_frame("three entries to arrive in the open tray", |f| {
        stilra_journey::frame::differs(f, &empty, AREA, 20)
    });
    journey.shot_frame("arrived", &three);
    journey.frames(10);
    assert!(
        !stilra_journey::frame::differs(&three, &journey.frame(), AREA, 0),
        "the tray kept moving after the arrivals"
    );

    desk.history(journey, "Dismiss", vec![Value::U32(ids[1])]);
    let two = journey.until_frame(
        "the dismissed entry to leave and the rest to close up",
        |f| stilra_journey::frame::differs(f, &three, AREA, 20),
    );
    journey.shot_frame("removed", &two);
    journey.frames(10);
    assert!(
        !stilra_journey::frame::differs(&two, &journey.frame(), AREA, 0),
        "the tray kept moving after a removal"
    );

    click(journey, bell, BUTTON_LEFT);
    journey.until_frame("the tray to close", |f| {
        stilra_journey::frame::differs(f, &two, AREA, 20)
    });
    click(journey, bell, BUTTON_LEFT);
    journey.until_frame("a fresh tray to match the animated removal", |f| {
        !stilra_journey::frame::differs(f, &two, AREA, 8)
    });

    for id in [ids[0], ids[2]] {
        desk.history(journey, "Dismiss", vec![Value::U32(id)]);
    }
    journey.until_frame("Clear all to leave the tray as empty as before", |f| {
        !stilra_journey::frame::differs(f, &empty, AREA, 8)
    });
    assert!(desk.snapshot(journey).1.is_empty());
}

stilra_journey::catalog!(NOTICE_CARD);
