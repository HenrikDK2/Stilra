//! A timed toast's countdown bar moves in paced steps, and hovering the toast freezes it.

use stilra_journey::{
    Clock, Control, Input, Journey, Meta, Options, frame,
    notify::{Desk, EXPIRED, Note, Value},
};

const NOTIFICATION_TIMER: Meta = Meta {
    name: "notification_timer",
    risk: "the countdown bar repaints on every frame instead of at most 30 steps a second, jumps \
           in large steps, keeps moving under the pointer, or the toast never closes by its \
           timeout",
    doc: "docs/behavior/behavior-surfaces.md#notifications",
    paths: &[
        "packages/notifications",
        "libs/services/notifications",
        "libs/protocol/wlclient",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey notification_wakes.py timer (case notification-timer): bar \
               steps and hover pause; wake counts and CPU stay in the profile suite",
};

const TIMEOUT_MS: u64 = 5000;
/// A 5 s bar of ~300 px moves ~60 px/s: one step is ~2 px (3-4 px of changed columns).
const MAX_STEP_PX: i32 = 6;
/// The daemon's clock is frozen while the second is sampled, so it holds exactly one
/// second of bar time: paced steps stay at most 30 (one more where the second starts
/// mid-step), far below the 120 frames a repaint-every-frame bar would change.
const MIN_STEPS: usize = 10;
const MAX_STEPS: usize = 31;
const HELD_FRAMES: usize = 60;
/// Frames in one second at the default 120 Hz.
const REFRESH: usize = 120;

fn ms(count: u64) -> std::time::Duration {
    std::time::Duration::from_millis(count)
}

#[test]
fn notification_timer() {
    stilra_journey::run(
        &NOTIFICATION_TIMER,
        Options::default(),
        |journey: &mut Journey| {
            let mut desk = Desk::start();
            let config = "notifications {\n client-timeout = honor-exact\n}\n";
            desk.daemon(journey, env!("CARGO_BIN_EXE_stilra-notify"), config);
            let idle = journey.frame();
            let id = desk.notify(
                journey,
                Note::new("Timed", "timer bar").timeout(TIMEOUT_MS as i32),
            );
            journey.until_frame("the toast to draw", |frame| {
                frame::changed(&idle, frame, 0).is_some()
            });

            // The first step may absorb scheduling lag under load, so it is not size-checked.
            // After the entry settled, one second of presented frames steps the bar.
            journey.advance(ms(1000));
            journey.frames(8);
            let mut steps = Vec::new();
            // Real time a loaded machine spends between frames would otherwise move the bar.
            journey.freeze_apps(true);
            journey.frames(1);
            let mut before = journey.frame();

            for _ in 0..REFRESH {
                journey.frames(1);
                let after = journey.frame();

                if let Some([_, _, width, _]) = frame::changed(&before, &after, 0) {
                    steps.push(width);
                }

                before = after;
            }

            journey.freeze_apps(false);

            assert!(
                (MIN_STEPS..=MAX_STEPS).contains(&steps.len()),
                "bar steps in one second: {steps:?}"
            );
            assert!(
                steps.iter().skip(1).all(|&width| width <= MAX_STEP_PX),
                "bar steps stay small: {steps:?}"
            );

            // Under the pointer the countdown holds: no frame changes at all.
            let layer = journey.layer("notifications").expect("the toast layer");
            let [x, y, width, height] = layer.rect.expect("a placed toast");
            journey.input(Input::PointerTo {
                x: f64::from(x + width / 2),
                y: f64::from(y + height / 2),
            });
            // Flush the pointer enter, then a bus round trip: the daemon has seen the
            // pointer before the clock moves (under load the bar otherwise kept going).
            journey.frames(1);
            desk.snapshot(journey);
            journey.advance(ms(500));
            // Clock frozen, let a commit drawn before the enter land before sampling.
            journey.until_still(10, |_| false);
            let held = journey.frame();

            for _ in 0..HELD_FRAMES {
                journey.frames(1);
            }

            assert_eq!(
                frame::changed(&held, &journey.frame(), 0),
                None,
                "the bar is frozen under the pointer"
            );
            journey.input(Input::PointerTo { x: 200.0, y: 600.0 });
            journey.advance(ms(TIMEOUT_MS));
            let closed = desk.signal(journey, "NotificationClosed", id);
            assert_eq!(closed[1], Value::U32(EXPIRED));
        },
    );
}

stilra_journey::catalog!(NOTIFICATION_TIMER);
