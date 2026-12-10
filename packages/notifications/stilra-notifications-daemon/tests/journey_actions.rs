//! The toast's own action button: hover and press feedback, a canceled drag, keyboard
//! focus, and the action reaching the client at integer output scales.

use stilra_journey::{
    BUTTON_LEFT, Clock, Control, Frame, Input, Journey, Meta, Options, frame,
    notify::{DISMISSED, Desk, Note, Value},
};

const NOTIFICATION_ACTIONS: Meta = Meta {
    name: "notification_actions",
    risk: "the toast action button shows no hover or press feedback, a press released outside \
           still fires it, Tab does not focus it, or Return does not send ActionInvoked and \
           close the toast as dismissed",
    doc: "docs/behavior/behavior-surfaces.md#notifications",
    paths: &[
        "packages/notifications",
        "libs/services/notifications",
        "libs/toolkit/ui",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "scripts/journey/notification_cases.py actions_at_integer_scales (case \
               notification-actions) and notification_toast.py native_action",
};

const ACTIONS_SCALE_2: Meta = Meta {
    name: "notification_actions_scale_2",
    ..NOTIFICATION_ACTIONS
};

fn at(journey: &mut Journey, x: i32, y: i32) {
    journey.input(Input::PointerTo {
        x: f64::from(x),
        y: f64::from(y),
    });
}

fn run(meta: &'static Meta, scale: i32) {
    let config = format!("output {{\n scale = {scale}\n}}\n");
    stilra_journey::run(
        meta,
        Options {
            config,
            ..Options::default()
        },
        |journey: &mut Journey| {
            let mut desk = Desk::start();
            desk.daemon(journey, env!("CARGO_BIN_EXE_stilra-notify"), "");
            let idle = journey.frame();
            let px = |length: i32| length * scale;
            let id = desk.notify(
                journey,
                Note::new("Ready", "Open the file").action("open", "Open"),
            );
            let baseline = idle.rgb(0, 0);
            let left = idle.width as i32 - px(332);
            let drawn = |frame: &Frame| {
                (px(18)..px(200)).any(|y| frame.rgb((left + px(80)) as usize, y as usize) != baseline)
            };
            let shown = journey.until_frame("the toast to draw", |frame| drawn(frame));
            let bottom = (px(18)..px(200))
                .rev()
                .find(|&y| shown.rgb((left + px(80)) as usize, y as usize) != baseline)
                .expect("the toast's lowest row");
            let (x, y) = (left + px(64), bottom - px(26));
            let bounds = [left + px(10), y - px(19), px(118), px(38)];
            let rest = journey.frame();

            at(journey, x, y);
            journey.until_frame("hover feedback", |frame| {
                frame::max_difference(&rest, frame, bounds) > 10
            });
            journey.frames(4);
            let hover = journey.frame();
            journey.input(Input::Button {
                code: BUTTON_LEFT,
                down: true,
            });
            // Drag off the button before releasing: nothing fires, the button rests.
            at(journey, left + px(6), y);
            journey.input(Input::Button {
                code: BUTTON_LEFT,
                down: false,
            });
            journey.until_frame("the button to rest after a canceled drag", |frame| {
                frame::max_difference(&rest, frame, bounds) <= 2
            });
            assert!(
                !desk.has_signal("ActionInvoked", id),
                "a drag released outside does not invoke the action"
            );

            journey.key("Tab");
            journey.until_frame("keyboard focus on the action", |frame| {
                frame::max_difference(&rest, frame, bounds) > 40
            });
            journey.key("Return");
            let invoked = desk.signal(journey, "ActionInvoked", id);
            assert_eq!(invoked[1], Value::String("open".into()));
            let closed = desk.signal(journey, "NotificationClosed", id);
            assert_eq!(closed[1], Value::U32(DISMISSED));
            journey.until_frame("the toast to leave", |frame| {
                frame::max_difference(&idle, frame, [left, 0, px(332), px(200)]) <= 2
            });
        },
    );
}

#[test]
fn notification_actions() {
    run(&NOTIFICATION_ACTIONS, 1);
}

#[test]
fn notification_actions_scale_2() {
    run(&ACTIONS_SCALE_2, 2);
}

stilra_journey::catalog!(NOTIFICATION_ACTIONS, ACTIONS_SCALE_2);
