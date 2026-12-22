//! The login screen on two monitors that are unplugged and plugged in while a password is
//! typed and while the session starts.

use crate::journey_greeter::{focused, launch, sessions};
use std::sync::mpsc;
use stilra_fakes::greetd::{Greetd, Reply};
use stilra_journey::{Frame, Journey, Meta, Options, Pixels};

const GREETER_MONITORS: Meta = Meta {
    name: "greeter_monitors",
    risk: "unplugging a monitor loses the typed password or the keyboard, a new monitor stays \
           without a login screen, or the login never finishes",
    doc: "docs/usage/monitors.md#unplug-and-return",
    paths: &[
        "packages/stilra-greeter/main/src",
        "packages/stilra-wm/main/src/handlers/session/session_lock.rs",
        "packages/stilra-wm/main/src/output",
    ],
    ..Meta::DEFAULT
};

const SIZE: (i32, i32) = (800, 600);

/// Whether each of `count` monitors shows a login screen: not one plain colour.
fn login_on(frame: &Frame, count: i32) -> bool {
    let screen = |column: i32| {
        let left = column * SIZE.0;
        let color = frame.rgb(left as usize, 0);
        frame.count([left, 0, SIZE.0, SIZE.1], color, 0) < (SIZE.0 * SIZE.1) as usize
    };

    frame.width == (count * SIZE.0) as usize && (0..count).all(screen)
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
        journey.until_frame("a login screen on both", |frame| login_on(frame, 2));

        journey.text("te");
        journey.ctl("output off WM-1").expect("unplugged");
        journey.until_frame("the login screen that is left", |frame| login_on(frame, 1));
        journey.text("st");
        journey.ctl("output on WM-1").expect("plugged in again");
        let both = journey.until_frame("a login screen on both again", |f| login_on(f, 2));
        journey.shot_frame("both", &both);

        journey.key("Return");
        journey.ctl("output off WM-2").expect("unplugged");
        journey.until("the session to start", |_| session.try_recv() == Ok(true));
        assert!(journey.until_exit(greeter), "the greeter exits");
    });
}

stilra_journey::catalog!(GREETER_MONITORS);
