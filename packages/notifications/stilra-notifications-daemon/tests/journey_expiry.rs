//! Popup expiry on the case clock: urgency defaults, client limits, hover pause.

use std::time::Duration;
use stilra_journey::{
    Clock, Control, Input, Journey, Meta, Options,
    notify::{CRITICAL, Desk, EXPIRED, LOW, NORMAL, Note, Value},
};

const NOTIFICATION_EXPIRY: Meta = Meta {
    name: "notification_expiry",
    risk: "a popup outlives its urgency timeout or closes early, a critical popup expires, a \
           client timeout of zero pins an ordinary popup, or hovering the stack does not pause \
           and resume expiry",
    doc: "docs/behavior/behavior-surfaces.md#notifications",
    paths: &[
        "packages/notifications",
        "libs/services/notifications",
        "libs/toolkit/ui",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey notification_expiry.py expiry (case notification-expiry)",
};

const CONFIG: &str = "notifications {\n timeout-low = 1500\n timeout-normal = 3000\n}\n";
const LOW_MS: u64 = 1500;
const NORMAL_MS: u64 = 3000;

fn ms(count: u64) -> Duration {
    Duration::from_millis(count)
}

fn urgent(note: Note, level: u8) -> Note {
    note.hint("urgency", Value::Byte(level))
}

/// Whether notification `id` is still shown as a popup.
fn open(desk: &mut Desk, journey: &mut Journey, id: u32) -> bool {
    desk.snapshot(journey)
        .1
        .iter()
        .any(|row| row.id == id && row.open)
}

#[test]
fn notification_expiry() {
    stilra_journey::run(
        &NOTIFICATION_EXPIRY,
        Options::default(),
        |journey: &mut Journey| {
            let mut desk = Desk::start();
            desk.daemon(journey, env!("CARGO_BIN_EXE_stilra-notify"), CONFIG);

            // The server default timeout follows urgency.
            let low = desk.notify(journey, urgent(Note::new("Low", "short").timeout(-1), LOW));
            let normal = desk.notify(
                journey,
                urgent(Note::new("Normal", "longer").timeout(-1), NORMAL),
            );
            let critical = desk.notify(
                journey,
                urgent(Note::new("Critical", "stays").timeout(-1), CRITICAL),
            );
            journey.until("the popup to map", |j| j.layer("notifications").is_some());

            journey.advance(ms(LOW_MS - 200));
            assert!(open(&mut desk, journey, low), "low lives its 1.5 s");
            journey.advance(ms(200));
            let closed = desk.signal(journey, "NotificationClosed", low);
            assert_eq!(closed[1], Value::U32(EXPIRED));
            assert!(open(&mut desk, journey, normal), "normal outlives low");

            journey.advance(ms(NORMAL_MS - LOW_MS));
            let closed = desk.signal(journey, "NotificationClosed", normal);
            assert_eq!(closed[1], Value::U32(EXPIRED));

            // A critical popup stays until dismissed.
            journey.advance(ms(NORMAL_MS + 1000));
            assert!(open(&mut desk, journey, critical), "critical stays");
            desk.history(journey, "Dismiss", vec![Value::U32(critical)]);

            // A client asking for no timeout cannot pin an ordinary popup.
            let pinned = desk.notify(journey, Note::new("Chatty", "timeout zero").timeout(0));
            journey.advance(ms(NORMAL_MS - 100));
            assert!(open(&mut desk, journey, pinned), "pinned lives its 3 s");
            journey.advance(ms(100));
            desk.signal(journey, "NotificationClosed", pinned);

            // The pointer over the stack pauses expiry; leaving resumes it.
            let paused = desk.notify(journey, Note::new("Hover", "pause").timeout(-1));
            journey.until("the popup to map", |j| j.layer("notifications").is_some());
            let layer = journey.layer("notifications").expect("the toast layer");
            let [x, y, width, height] = layer.rect.expect("a placed toast");
            journey.input(Input::PointerTo {
                x: f64::from(x + width / 2),
                y: f64::from(y + height / 2),
            });
            // Flush the pointer enter, then a bus round trip: the daemon has seen the
            // pointer before the clock jumps (under load it otherwise expired first).
            journey.frames(1);
            assert!(
                open(&mut desk, journey, paused),
                "the hovered popup is open"
            );
            journey.advance(ms(NORMAL_MS * 2));
            assert!(open(&mut desk, journey, paused), "hover holds the popup");
            journey.input(Input::PointerTo { x: 200.0, y: 600.0 });
            journey.frames(1);
            assert!(
                open(&mut desk, journey, paused),
                "the popup is open before resume expiry"
            );
            journey.advance(ms(NORMAL_MS));
            let closed = desk.signal(journey, "NotificationClosed", paused);
            assert_eq!(closed[1], Value::U32(EXPIRED));
        },
    );
}

stilra_journey::catalog!(NOTIFICATION_EXPIRY);
