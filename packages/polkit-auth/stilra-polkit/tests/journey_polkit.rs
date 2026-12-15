//! The polkit agent's dialog against a private authority (`stilra_fakes::polkit`) on a
//! private bus: registration, cancel, details, password editing and authentication,
//! unregistration at teardown. Output scale 1.15, as in the Python case, where the footer
//! buttons once overflowed the card.

use std::sync::mpsc::{self, Receiver, Sender};
use stilra_dbus::{Kind, Message, testing::TestBus};
use stilra_fakes::polkit::{Authority, HELPER_SCRIPT};
use stilra_journey::{
    BUTTON_LEFT, Clock, Control, Frame, Input, Journey, Meta, Options, Pixels, Rect, frame,
    lockgreet,
};

const POLKIT_DIALOG: Meta = Meta {
    name: "polkit_dialog",
    risk: "The polkit agent does not register, draws outside a rounded card or clips its \
           footer buttons at fractional scale, answers Cancel with anything but Cancelled, \
           does not register again after the authority restarts, loses the details toggle, text cursor or select-all replacement, does not \
           authenticate the right password, or leaves the dialog or its registration behind",
    doc: "docs/usage/session.md#polkit-agent",
    paths: &[
        "packages/polkit-auth/stilra-polkit/src/main.rs",
        "packages/polkit-auth/stilra-polkit/src/dialog.rs",
        "packages/polkit-auth/stilra-polkit/src/view.rs",
        "libs/services/polkit",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey polkit_cases.py polkit (agent steps: register, cancel, \
               authenticate; ssh-askpass, network secrets and keyring prompt not ported)",
};

/// `accent-soft`, the selection colour the case sets (polkit_cases.py `SELECTION`).
const SELECTION: u32 = 0x2b_52_7d;
const CONFIG: &str = "theme {\n accent-soft = #2b527d\n}\n";
/// Footer buttons at scale 1.15 on 1280x800 with details collapsed: Cancel, Authenticate,
/// 32 logical px tall (Modal::ACTIONS) on the 432 logical px card (Modal::WIDTH).
const CANCEL: Rect = [607, 501, 101, 36];
const AUTHENTICATE: Rect = [718, 501, 142, 36];
/// The details toggle and the password field.
const DETAILS: (f64, f64) = (469.0, 458.0);
const FIELD: Rect = [419, 395, 441, 41];

enum Event {
    Registered,
    Answer(Box<Message>),
    Unregistered,
}

enum Ask {
    /// One `BeginAuthentication` with this cookie.
    Cookie(&'static str),
    /// The authority drops its name and owns it again: serve the agent's registration anew.
    Reown,
    /// The agent exits: serve its unregistration, then the next agent's registration.
    Restart,
}

/// The authority's side of the conversation on its own thread: registration, then one
/// `BeginAuthentication` per cookie sent, then unregistration once the sender is dropped.
fn authority(address: String) -> (Sender<Ask>, Receiver<Event>) {
    let (asks, cookies) = mpsc::channel::<Ask>();
    let (events, answers) = mpsc::channel();

    std::thread::spawn(move || {
        let mut authority = Authority::start(&address).expect("own the authority names");
        let mut agent = authority
            .serve_registration("journey")
            .expect("serve the agent registration");
        let _ = events.send(Event::Registered);

        for ask in cookies {
            let cookie = match ask {
                Ask::Cookie(cookie) => cookie,
                Ask::Reown => {
                    authority.reown().expect("own the authority name again");
                    agent = authority
                        .serve_registration("journey")
                        .expect("serve the agent's registration with the new owner");
                    let _ = events.send(Event::Registered);
                    continue;
                }
                Ask::Restart => {
                    authority
                        .serve_unregister()
                        .expect("serve UnregisterAuthenticationAgent");
                    let _ = events.send(Event::Unregistered);
                    agent = authority
                        .serve_registration("journey")
                        .expect("serve the next agent's registration");
                    let _ = events.send(Event::Registered);
                    continue;
                }
            };

            let serial = authority
                .begin_authentication(&agent, cookie)
                .expect("send BeginAuthentication");
            let answer = authority.response(serial).expect("the agent's answer");
            let _ = events.send(Event::Answer(Box::new(answer)));
        }

        authority
            .serve_unregister()
            .expect("serve UnregisterAuthenticationAgent");
        let _ = events.send(Event::Unregistered);
    });

    (asks, answers)
}

fn answer(journey: &mut Journey, events: &Receiver<Event>) -> Box<Message> {
    let mut answer = None;
    journey.until("the agent to answer the authority", |_| {
        if let Ok(Event::Answer(message)) = events.try_recv() {
            answer = Some(message);
        }

        answer.is_some()
    });

    answer.expect("answered")
}

fn until_event(journey: &mut Journey, events: &Receiver<Event>, what: &str, want: Event) {
    let want = std::mem::discriminant(&want);
    journey.until(what, |_| {
        events
            .try_recv()
            .is_ok_and(|event| std::mem::discriminant(&event) == want)
    });
}

fn stop(journey: &mut Journey, agent: usize) {
    journey.app(agent).terminate();
    assert!(journey.until_exit(agent), "the agent exits 0 on SIGTERM");
}

fn shift(rect: Rect, down: i32) -> Rect {
    [rect[0], rect[1] + down, rect[2], rect[3]]
}

fn point(rect: Rect) -> (f64, f64) {
    (
        f64::from(rect[0] + rect[2] / 2),
        f64::from(rect[1] + rect[3] / 2),
    )
}

fn click(journey: &mut Journey, (x, y): (f64, f64)) {
    journey.input(Input::PointerTo { x, y });
    journey.input(Input::Button {
        code: BUTTON_LEFT,
        down: true,
    });
    journey.input(Input::Button {
        code: BUTTON_LEFT,
        down: false,
    });
}

/// Both footer buttons drawn whole inside the card (polkit_cases.py `complete_footer`):
/// fill at both ends of each, card colour above and below each.
fn footer_fits(frame: &Frame, down: i32) -> bool {
    [CANCEL, AUTHENTICATE].into_iter().all(|button| {
        let [x, y, width, height] = shift(button, down);
        let card = frame.rgb((x + width / 2) as usize, (y - 4) as usize);
        let below = frame.rgb((x + width / 2) as usize, (y + height + 4) as usize);
        let fill = |column: i32, row: i32| frame.rgb(column as usize, row as usize);

        frame::distance(card, below) <= 2
            && [x + 4, x + width - 5].into_iter().all(|column| {
                [y + 4, y + height - 5]
                    .into_iter()
                    .all(|row| frame::distance(fill(column, row), card) >= 6)
            })
    })
}

/// The dialog's drawn extent; its corners stay background (a rounded card) and nothing
/// is drawn just outside it.
fn card(frame: &Frame, idle: &Frame) -> Rect {
    let card = frame::changed(frame, idle, 2).expect("the dialog drew");
    let [x, y, width, height] = card;

    for (column, row) in [
        (x, y),
        (x + width - 1, y),
        (x, y + height - 1),
        (x + width - 1, y + height - 1),
    ] {
        let (column, row) = (column as usize, row as usize);
        assert!(
            frame::distance(frame.rgb(column, row), idle.rgb(column, row)) <= 2,
            "the card corner ({column}, {row}) is rounded"
        );
    }

    card
}

/// A dialog drawn inside a bounded rounded card with a whole footer, Cancel hover and
/// press feedback, Cancel answering `Cancelled`, and the dialog gone afterwards.
fn cancel(journey: &mut Journey, asks: &Sender<Ask>, events: &Receiver<Event>, idle: &Frame) {
    asks.send(Ask::Cookie("cancel")).expect("ask");
    let shown = journey.until_frame("the dialog with a whole footer", |frame| {
        frame::changed(frame, idle, 2).is_some() && footer_fits(frame, 0)
    });
    let [x, y, width, height] = card(&shown, idle);

    for edge in [[x, y - 4, width, 2], [x, y + height + 2, width, 2]] {
        let drawn = frame::max_difference(&shown, idle, edge);
        assert!(drawn <= 2, "drawn outside the card at {edge:?}: {drawn}");
    }

    journey.input(Input::PointerTo {
        x: point(CANCEL).0,
        y: point(CANCEL).1,
    });
    let hovered = journey.until_frame("Cancel hover feedback", |frame| {
        frame::differs(frame, &shown, CANCEL, 3)
    });
    journey.input(Input::Button {
        code: BUTTON_LEFT,
        down: true,
    });
    journey.until_frame("Cancel press feedback", |frame| {
        frame::differs(frame, &hovered, CANCEL, 2)
    });
    journey.input(Input::Button {
        code: BUTTON_LEFT,
        down: false,
    });
    let cancelled = answer(journey, events);
    assert_eq!(
        cancelled.error_name.as_deref(),
        Some("org.freedesktop.PolicyKit1.Error.Cancelled"),
        "Cancel answers Cancelled"
    );
    journey.until_frame("the cancelled dialog to close", |frame| {
        !frame::differs(frame, idle, [0, 0, 1280, 800], 2)
    });
}

/// Details expand with the footer whole, the field shows the text cursor, a select-all
/// replaces the wrong text, the right password authenticates, and the dialog closes.
fn authenticate(
    journey: &mut Journey,
    asks: &Sender<Ask>,
    events: &Receiver<Event>,
    idle: &Frame,
    agent: usize,
) {
    asks.send(Ask::Cookie("authorize")).expect("ask");
    let shown = journey.until_frame("the second dialog", |frame| {
        frame::changed(frame, idle, 2).is_some() && footer_fits(frame, 0)
    });
    let collapsed = card(&shown, idle);
    click(journey, DETAILS);
    // Action and command are two 20 px rows at scale 1.15. Wait for both, not the first moving frame.
    let expanded = journey.until_frame("both detail rows to appear", |frame| {
        frame::changed(frame, idle, 2).is_some_and(|card| card[3] == collapsed[3] + 46)
    });
    let opened = card(&expanded, idle);
    // The card grows around its centre: the footer moves by half the growth.
    let down = opened[1] + opened[3] - (collapsed[1] + collapsed[3]);
    assert!(
        footer_fits(&expanded, down),
        "both buttons fit with details expanded"
    );

    let field = shift(FIELD, down - (opened[3] - collapsed[3]));
    // Clicking Details focused it; the click on the field moves focus back to it.
    click(journey, point(field));
    journey.until("the text cursor over the password field", |journey| {
        lockgreet::cursor_shapes(journey.app(agent)).last() == Some(&lockgreet::SHAPE_TEXT)
    });
    journey.text("swrong reply");
    journey.key("Shift+Home");
    journey.until_frame("the select-all highlight", |frame| {
        frame.count(field, frame::rgb(SELECTION), 2) > 200
    });
    journey.text("secret");
    click(journey, point(shift(AUTHENTICATE, down)));
    let granted = answer(journey, events);
    assert_eq!(
        granted.kind,
        Kind::Return,
        "the right password authenticates: {:?}",
        granted.error_name
    );
    journey.until_frame("the dialog to close", |frame| {
        !frame::differs(frame, idle, [0, 0, 1280, 800], 2)
    });
}

#[test]
fn polkit_dialog() {
    let options = Options {
        config: "output {\n scale = 1.15\n}\n".into(),
        ..Options::default()
    };

    stilra_journey::run(&POLKIT_DIALOG, options, |journey| {
        let bus = TestBus::start().expect("dbus-daemon for the private system bus");
        let config = journey.root().join("config/stilra");
        std::fs::create_dir_all(&config).expect("app config directory");
        std::fs::write(config.join("config"), CONFIG).expect("theme config");
        let helper = journey.home().join("polkit-helper");
        lockgreet::executable(&helper, HELPER_SCRIPT);
        let (asks, events) = authority(bus.address().to_owned());
        let idle = journey.frame();
        let helper = helper.display().to_string();
        let env = [
            ("DBUS_SYSTEM_BUS_ADDRESS", bus.address()),
            ("STILRA_POLKIT_HELPER", helper.as_str()),
            ("WAYLAND_DEBUG", "client"),
        ];
        let agent = journey.launch_env(env!("CARGO_BIN_EXE_stilra-polkit"), &[], &env);
        until_event(journey, &events, "the agent to register", Event::Registered);

        // The authority restarts: the agent registers again instead of exiting.
        asks.send(Ask::Reown).expect("ask");
        until_event(
            journey,
            &events,
            "the agent to register with the new owner",
            Event::Registered,
        );

        cancel(journey, &asks, &events, &idle);

        // The fixture's WAYLAND_SOCKET serves one connection and the agent connects per
        // dialog, so the second dialog needs a second agent: the first one unregisters.
        asks.send(Ask::Restart).expect("ask");
        stop(journey, agent);
        until_event(
            journey,
            &events,
            "the agent to unregister",
            Event::Unregistered,
        );
        let agent = journey.launch_env(env!("CARGO_BIN_EXE_stilra-polkit"), &[], &env);
        until_event(
            journey,
            &events,
            "the next agent to register",
            Event::Registered,
        );

        authenticate(journey, &asks, &events, &idle, agent);

        // Teardown unregisters.
        drop(asks);
        stop(journey, agent);
        until_event(
            journey,
            &events,
            "the agent to unregister",
            Event::Unregistered,
        );
    });
}

stilra_journey::catalog!(POLKIT_DIALOG);
