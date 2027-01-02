//! The login screen on two monitors that are unplugged and plugged in while a password is
//! typed and while the session starts.

use crate::journey_greeter::{focused, launch, sessions};
use std::sync::mpsc;
use stilra_fakes::greetd::{Greetd, Reply};
use stilra_journey::{
    Frame, Journey, Meta, Options, Pixels,
    lockgreet::{clock, commits},
};

const GREETER_MONITORS: Meta = Meta {
    name: "greeter_monitors",
    risk: "the login screen shows on another monitor than the primary one or on several, \
           unplugging a monitor loses the typed password or the keyboard, a new monitor stays \
           plain, the others are drawn again for every key, or the login never finishes",
    doc: "docs/usage/monitors.md#primary-monitor",
    paths: &[
        "packages/stilra-greeter/main/src",
        "packages/stilra-wm/lifecycle/src/session_lock.rs",
        "packages/stilra-wm/main/src/output",
        "packages/stilra-wm/dispatch-base/src/output_cycle",
        "packages/stilra-wm/output/src",
        "packages/stilra-wm/view-model/src",
        "packages/stilra-wm/window/src",
        "packages/stilra-wm/color-ops/src",
        "packages/stilra-wm/commit-intake/src",
        "packages/stilra-wm/dispatch-base/src",
        "packages/stilra-wm/state/src",
        "packages/stilra-wm/window-ops/src",
    ],
    ..Meta::DEFAULT
};

const SIZE: (i32, i32) = (800, 600);

/// Whether of `count` monitors the one in `column` shows the login screen, and the others only
/// their backdrop. It is never on another one, not even for a frame.
fn login_on(frame: &Frame, count: i32, column: i32) -> bool {
    let monitors = 0..count.min(frame.width as i32 / SIZE.0);
    let clocks: Vec<_> = monitors.filter(|at| clock(frame, at * SIZE.0)).collect();
    assert!(clocks.len() <= 1, "on several monitors: {clocks:?}");
    let plain = |at: i32| {
        let color = frame.rgb((at * SIZE.0) as usize, 0);
        let whole = [at * SIZE.0, 0, SIZE.0, SIZE.1];
        frame.count(whole, color, 0) == (SIZE.0 * SIZE.1) as usize
    };

    frame.width == (count * SIZE.0) as usize && clocks == [column] && !(0..count).any(plain)
}

/// Pixels of the dots in the password field on the monitor in `column`.
fn dots(frame: &Frame, column: i32) -> usize {
    let field = [column * SIZE.0 + 300, 320, 60, 12];
    let bright = |rgb: [u8; 3]| rgb.iter().all(|&channel| channel > 150);
    let pixels = frame.pixels(field);
    pixels.filter(|&(_, _, rgb)| bright(rgb)).count()
}

#[test]
fn greeter_monitors() {
    let options = Options {
        size: SIZE,
        outputs: 2,
        ..Options::default()
    };

    stilra_journey::run(&GREETER_MONITORS, options, |journey: &mut Journey| {
        let root = journey.root().to_owned();
        let share = sessions(&root);
        let greetd = Greetd::bind(&root.join("greetd")).expect("bind the private greetd socket");
        let (started, session) = mpsc::channel();
        std::thread::spawn(move || {
            let mut conversation = greetd.accept().expect("the greeter connects");
            let request = conversation.login_attempt("journey", "test", &Reply::Success);
            let _ = started.send(request.is_ok());
        });

        let greeter = launch(journey, &share);
        journey.until("keyboard focus on the greeter", |journey| {
            focused(journey.app(greeter))
        });
        journey.until_frame("the login screen on the primary", |f| login_on(f, 2, 0));

        let drawn = commits(&journey.app(greeter).log(), "WM-2");
        journey.click(SIZE.0 + 400, 325);
        journey.text("te");
        let typed = journey.until_frame("two dots there", |frame| dots(frame, 0) > 20);
        assert!(login_on(&typed, 2, 0));
        assert_eq!(commits(&journey.app(greeter).log(), "WM-2"), drawn);
        let half = dots(&typed, 0);
        journey.shot_frame("typed", &typed);

        journey.ctl("output off WM-1").expect("unplugged");
        journey.until_frame("it moves with what is typed", |frame| {
            login_on(frame, 1, 0) && dots(frame, 0) == half
        });
        journey.text("s");
        journey.ctl("output on WM-1").expect("plugged in again");
        journey.until_frame("it returns to the primary", |f| login_on(f, 2, 0));
        journey.ctl("output primary WM-2").expect("a new primary");
        journey.until_frame("it follows the primary", |frame| {
            login_on(frame, 2, 1) && dots(frame, 1) > half
        });
        // Reverse the commit order without unplugging either monitor.
        for (primary, column) in [("WM-1", 0), ("WM-2", 1)] {
            journey
                .ctl(&format!("output primary {primary}"))
                .expect("switch primary");
            journey.until_frame("one sign-in after the switch", |frame| {
                login_on(frame, 2, column) && dots(frame, column) > half
            });
        }

        journey.text("t");
        journey.key("Return");
        journey.ctl("output off WM-1").expect("unplugged");
        journey.until("the session to start", |_| session.try_recv() == Ok(true));
        assert!(journey.until_exit(greeter), "the greeter exits");
    });
}

stilra_journey::catalog!(GREETER_MONITORS);
