//! The greeter against the in-process compositor and a private greetd
//! (`stilra_fakes::greetd`): the remembered session, a rejected password, pointer feedback
//! on every control, account and session choice, and a successful retry that starts and
//! remembers the chosen session through the same greeter connection.
//!
//! The greeter is started directly as a lock client; in the product the compositor starts
//! it (`wm --greeter`), which the tier-2 boot covers.

use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
};

use stilra_fakes::greetd::{Greetd, Reply, Request};
use stilra_journey::{
    BUTTON_LEFT, Clock, Control, Frame, Input, Journey, Meta, Options, Pixels, Rect, frame,
    lockgreet::{SHAPE_DEFAULT, SHAPE_POINTER, SHAPE_TEXT, Shapes},
};

const GREETER_CHOICES: Meta = Meta {
    name: "greeter_choices",
    risk: "The greeter ignores the remembered session, hides a rejected password, cannot retry, \
           loses hover, press or press-cancel feedback or the text cursor on its controls, lets \
           a manual account submit while empty, starts a session other than the one chosen \
           or does not remember it",
    doc: "docs/usage/session.md#greeter",
    paths: &[
        "packages/greeter/stilra-greeter/src",
        "libs/services/greetd",
        "libs/services/desktop/src/sessions.rs",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey greeter_cases.py greeter_choices (case greeter-choices)",
};

const USER: &str = "journey";
/// The greeter theme's danger colour, the rejected-password ring.
const DANGER: u32 = 0xff_6b_5e;
/// Where the pointer rests between controls: on the background, clear of every control.
const REST: (i32, i32) = (180, 445);

enum Event {
    Denied,
    Started(Request),
}

/// Plays greetd on one connection: reject `bad`, clean up, then accept the retry `test`.
fn greetd(path: &Path) -> (Receiver<Event>, mpsc::Sender<()>) {
    let greetd = Greetd::bind(path).expect("bind the private greetd socket");
    let (events, received) = mpsc::channel();
    let (retry, ready) = mpsc::channel();

    std::thread::spawn(move || {
        let mut conversation = greetd.accept().expect("the greeter connects");
        conversation
            .login_attempt(USER, "bad", &Reply::wrong_password())
            .expect("the rejected attempt");
        let _ = events.send(Event::Denied);
        // Start the bounded protocol read after the pointer checks have finished.
        ready.recv().expect("the journey submits its retry");
        let started = conversation
            .login_attempt(USER, "test", &Reply::Success)
            .expect("the accepted attempt");
        let _ = events.send(Event::Started(started));
    });

    (received, retry)
}

/// Two sessions in a private data directory; `b` is remembered for the user.
fn sessions(root: &Path) -> PathBuf {
    let share = root.join("share");
    let sessions = share.join("wayland-sessions");
    std::fs::create_dir_all(&sessions).expect("wayland-sessions");
    let chosen = root.join("chosen");

    for (id, label, command) in [
        (
            "a",
            "A different session",
            format!("touch {}", chosen.display()),
        ),
        ("b", "B remembered session", "false".into()),
    ] {
        std::fs::write(
            sessions.join(format!("{id}.desktop")),
            format!("[Desktop Entry]\nType=Application\nName={label}\nExec={command}\n"),
        )
        .expect("session entry");
    }

    let state = root.join("state/stilra");
    std::fs::create_dir_all(&state).expect("greeter state");
    std::fs::write(state.join("greeter"), format!("{USER}\n{USER}\tb\n")).expect("remembered");

    share
}

fn launch(journey: &mut Journey, share: &Path) -> usize {
    let greetd = journey.root().join("greetd").display().to_string();
    // Fonts stay reachable; other wayland-sessions directories do not (greeter_cases.py).
    let inherited = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    let share = std::iter::once(share.display().to_string())
        .chain(
            inherited
                .split(':')
                .filter(|dir| !dir.is_empty() && !Path::new(dir).join("wayland-sessions").is_dir())
                .map(str::to_owned),
        )
        .collect::<Vec<_>>()
        .join(":");
    let users = format!("{USER} zeta1 zeta2 zeta3 zeta4 zeta5");

    journey.launch_env(
        env!("CARGO_BIN_EXE_stilra-greeter"),
        &[],
        &[
            ("GREETD_SOCK", &greetd),
            ("STILRA_GREETER_USERS", &users),
            ("XDG_DATA_DIRS", &share),
            ("WAYLAND_DEBUG", "client"),
        ],
    )
}

fn crop((x, y): (i32, i32)) -> Rect {
    [x - 9, y - 6, 18, 12]
}

/// Pointer input on one greeter, with its cursor-shape requests read forward.
struct Pointer {
    greeter: usize,
    shapes: Shapes,
}

impl Pointer {
    fn new(greeter: usize) -> Self {
        Self {
            greeter,
            shapes: Shapes::default(),
        }
    }

    fn move_to(journey: &mut Journey, (x, y): (i32, i32)) {
        journey.input(Input::PointerTo {
            x: f64::from(x),
            y: f64::from(y),
        });
    }

    fn button(journey: &mut Journey, down: bool) {
        journey.input(Input::Button {
            code: BUTTON_LEFT,
            down,
        });
    }

    fn cursor(&mut self, journey: &mut Journey, shape: u32) {
        let (greeter, shapes) = (self.greeter, &mut self.shapes);
        journey.until(&format!("cursor shape {shape}"), |journey| {
            shapes.next(journey.app(greeter), shape)
        });
    }

    fn click(journey: &mut Journey, point: (i32, i32)) {
        Self::move_to(journey, point);
        Self::button(journey, true);
        Self::button(journey, false);
    }

    /// `greeter_cases.py` `feedback`: hover with the pointer cursor, press, leave (press
    /// cancelled, plain look), return (hover look, not pressed), release, leave.
    fn feedback(&mut self, journey: &mut Journey, point: (i32, i32)) -> Frame {
        let area = crop(point);
        let before = journey.frame();
        let what = format!("{point:?}");
        Self::move_to(journey, point);
        self.cursor(journey, SHAPE_POINTER);
        let hover = journey.until_frame(&format!("hover at {what}"), |frame| {
            frame::max_difference(frame, &before, area) > 3
        });
        Self::button(journey, true);
        journey.until_frame(&format!("press at {what}"), |frame| {
            frame::max_difference(frame, &hover, area) > 2
        });
        Self::move_to(journey, REST);
        self.cursor(journey, SHAPE_DEFAULT);
        journey.until_frame(&format!("press cancelled at {what}"), |frame| {
            frame::max_difference(frame, &before, area) <= 2
        });
        Self::move_to(journey, point);
        self.cursor(journey, SHAPE_POINTER);
        journey.until_frame(&format!("hover again at {what}"), |frame| {
            frame::max_difference(frame, &hover, area) <= 2
        });
        Self::button(journey, false);
        Self::move_to(journey, REST);
        self.cursor(journey, SHAPE_DEFAULT);
        journey.until_frame(&format!("plain again at {what}"), |frame| {
            frame::max_difference(frame, &before, area) <= 2
        })
    }
}

/// Waits until `trigger` visibly changes the area around `point`.
fn transition(journey: &mut Journey, point: (i32, i32), trigger: impl FnOnce(&mut Journey)) {
    let before = journey.frame();
    trigger(journey);
    journey.until_frame(&format!("a transition at {point:?}"), |frame| {
        frame::max_difference(frame, &before, crop(point)) > 10
    });
}

fn greeter_log(journey: &Journey) -> String {
    std::fs::read_to_string(journey.root().join("state/stilra/logs/stilra-greeter.log"))
        .unwrap_or_default()
}

/// Whether the greeter's surface has keyboard focus (`WAYLAND_DEBUG` `wl_keyboard.enter`).
fn focused(app: &stilra_journey::App) -> bool {
    app.log()
        .lines()
        .any(|line| line.contains("<- wl_keyboard@") && line.contains(".enter, "))
}

fn danger_ring(frame: &Frame) -> bool {
    let all = [0, 0, frame.width as i32, frame.height as i32];

    !frame
        .rows_with_run(all, frame::rgb(DANGER), 0, 8)
        .is_empty()
}

/// Controls along the footer, then account choice and manual entry.
fn accounts(journey: &mut Journey, pointer: &mut Pointer) {
    for x in [50, 400, 748, 776] {
        pointer.feedback(journey, (x, 576));
    }

    pointer.feedback(journey, (400, 281));
    transition(journey, (400, 300), |journey| {
        Pointer::click(journey, (400, 576))
    });
    pointer.feedback(journey, (488, 218));
    pointer.feedback(journey, (400, 291));
    pointer.feedback(journey, (400, 380));
    transition(journey, (330, 220), |journey| {
        Pointer::click(journey, (400, 380))
    });
    // The manual account field shows the text cursor; empty, Continue keeps the arrow.
    Pointer::move_to(journey, (400, 246));
    pointer.cursor(journey, SHAPE_TEXT);
    Pointer::move_to(journey, (400, 380));
    pointer.cursor(journey, SHAPE_DEFAULT);
    transition(journey, (315, 246), |journey| journey.text("test"));
    // Typing enables Continue under a stationary pointer. Leave before testing a new hover.
    pointer.cursor(journey, SHAPE_POINTER);
    Pointer::move_to(journey, REST);
    pointer.cursor(journey, SHAPE_DEFAULT);
    pointer.feedback(journey, (400, 380));
    transition(journey, (400, 300), |journey| {
        Pointer::click(journey, (488, 218))
    });
}

/// Opens the session list, checks its rows, chooses the first session and prepares the
/// password for pointer submission.
fn session_and_password(journey: &mut Journey, pointer: &mut Pointer) -> Frame {
    let closed = journey.frame();
    Pointer::click(journey, (50, 576));
    journey.until_frame("the session list to open", |frame| {
        frame::max_difference(frame, &closed, crop((50, 523))) > 10
    });

    for y in [501, 523, 545] {
        pointer.feedback(journey, (50, y));
    }

    Pointer::click(journey, (50, 523));
    journey.until_frame("the session list to close", |frame| {
        frame::max_difference(frame, &closed, crop((50, 523))) <= 2
    });

    Pointer::move_to(journey, (400, 324));
    pointer.cursor(journey, SHAPE_TEXT);
    transition(journey, (310, 323), |journey| journey.text("test"));
    pointer.feedback(journey, (492, 324))
}

#[test]
fn greeter_choices() {
    let options = Options {
        size: (800, 600),
        ..Options::default()
    };

    stilra_journey::run(&GREETER_CHOICES, options, |journey| {
        let root = journey.root().to_owned();
        let share = sessions(&root);
        let (events, retry) = greetd(&root.join("greetd"));

        // The remembered session is the default; a wrong password shows the danger ring.
        let greeter = launch(journey, &share);
        journey.until("the remembered session as default", |journey| {
            let log = greeter_log(journey);
            log.lines().any(|row| {
                row.contains(r#"remembered=Some("b")"#) && row.contains(r#"session="b""#)
            })
        });
        journey.until("keyboard focus on the greeter", |journey| {
            focused(journey.app(greeter))
        });
        journey.text("bad");
        journey.key("Return");
        journey.until("greetd to reject the password", |_| {
            matches!(events.try_recv(), Ok(Event::Denied))
        });
        journey.until("the greeter to log the denial", |journey| {
            greeter_log(journey).contains("denied=true")
        });
        {
            let matched = journey.until_frame("the danger ring", danger_ring);
            journey.shot_frame("password-rejected", &matched);
        }

        // Retry in the same live greeter after checking every choice and its feedback.
        let mut pointer = Pointer::new(greeter);
        accounts(journey, &mut pointer);
        {
            let matched = session_and_password(journey, &mut pointer);
            journey.shot_frame("retry-ready", &matched);
        }
        retry.send(()).expect("greetd waits for the retry");
        Pointer::click(journey, (492, 324));

        let mut started = None;
        journey.until("greetd to start the session", |_| {
            if let Ok(Event::Started(request)) = events.try_recv() {
                started = Some(request);
            }

            started.is_some()
        });
        assert!(
            journey.until_exit(greeter),
            "the greeter exits 0 after start_session"
        );
        // greetd runs `cmd` through a shell; each word arrives single-quoted.
        let command = started.expect("started").cmd.join(" ");
        let words: Vec<&str> = command
            .split_whitespace()
            .map(|word| word.trim_matches('\''))
            .collect();
        let chosen = root.join("chosen").display().to_string();
        assert_eq!(words, ["touch", &chosen], "the chosen session starts");
        let remembered =
            std::fs::read_to_string(root.join("state/stilra/greeter")).expect("remembered choices");
        assert!(
            remembered.contains(&format!("{USER}\ta")),
            "the chosen session is remembered: {remembered:?}"
        );
    });
}

stilra_journey::catalog!(GREETER_CHOICES);
