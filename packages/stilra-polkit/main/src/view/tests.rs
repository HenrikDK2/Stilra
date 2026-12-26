use super::*;
use crate::{Challenge, Message, Request, dialog::Outcome};
use stilra_app::overlay::Input;
use stilra_input::keys::{KEY_ESC, KEY_SPACE, KEY_TAB};
use stilra_polkit_agent::identity::Account;
use stilra_sys::event::{Poll, SignalWatch};
use stilra_ui::{
    Painter, Shapes, Text, Theme,
    interact::{PointerFeedback, PointerHit},
};
use stilra_wlclient::{KeyEvent, KeyMods};

fn prompt() -> Dialog {
    let mut dialog = Dialog::new(Request {
        call: Message::call("org.example.Test", "/", "org.example.Test", "Test", vec![]),
        challenge: Challenge {
            action: "Example".into(),
            message: String::new(),
            cookie: String::new(),
            users: vec![Account {
                uid: 1000,
                login: "example".into(),
                display: "Example".into(),
            }],
            details: vec!["Command".into(), "Example".into(), "Example".into()],
        },
    });
    dialog.prompt = Some(("Password".into(), false));
    dialog.answer.insert('x');
    dialog
}

fn render(dialog: &Dialog, feedback: &PointerFeedback<usize>) -> Layout {
    let size = size(dialog);
    let mut pixels = vec![0; (size.width * size.height) as usize];
    let mut shapes = Shapes::default();
    let mut text = Text::hermetic();
    let mut painter = Painter::new(
        &mut pixels,
        (size.width as i32, size.height as i32),
        1,
        &mut shapes,
    );
    paint(
        dialog,
        &mut painter.widgets(&mut text, &Theme::default()),
        size,
        true,
        PointerPaint::new(feedback, 0),
    )
}

#[test]
fn disclosure_tracks_current_rows_and_keeps_the_prompt_live() {
    let mut dialog = prompt();
    let height = detail_height(&dialog);
    assert_eq!(height, 4 * DETAIL_HEIGHT);
    dialog.details.toggle(0, 100);
    assert!(matches!(dialog.frame(50), (true, Some(_))));
    assert_eq!(dialog.details.height(height), height / 2);
    assert!(dialog.can_submit());
    assert_eq!(dialog.focus, 2);
    dialog.details.toggle(50, 100);
    assert_eq!(dialog.frame(150), (true, None));
    assert_eq!(dialog.details.height(height), 0);
    assert_eq!(dialog.frame(151), (false, None));

    dialog.details.toggle(152, 0);
    assert_eq!(dialog.details.height(height), height);
    assert!(!dialog.details.moving());
    dialog.details.toggle(153, 100);
    dialog.finish(Outcome::Cancelled);
    assert!(dialog.answer.is_empty());
}

#[test]
fn moving_details_retest_the_stationary_pointer_and_reverse_by_keyboard() {
    let mut dialog = prompt();
    dialog.focus = 0;
    dialog.details.toggle(0, 0);
    let mut feedback = PointerFeedback::default();
    let open = render(&dialog, &feedback);
    let (x, y) = open.controls[0].center();
    let hit = |dialog: &Dialog, layout: &Layout| dialog.hit(layout, f64::from(x), f64::from(y));
    let initial = hit(&dialog, &open);
    assert!(initial == PointerHit::Action(0));
    feedback.button(initial, true, 0);
    let now = stilra_wlclient::monotonic_ns();
    dialog.details.toggle(0, now * 2);
    dialog.frame(now);
    let halfway = render(&dialog, &feedback);
    let current = hit(&dialog, &halfway);
    assert!(current == PointerHit::None);
    feedback.track(current.action(), 50);
    assert_eq!(feedback.hovered(), None);
    assert_eq!(feedback.pressed(), None);

    let enter = Input::Key(KeyEvent {
        key: 28,
        sym: 0xff0d,
        text: None,
        mods: KeyMods::NONE,
        repeated: false,
    });
    dialog.input(
        enter,
        &halfway,
        &SignalWatch::new().unwrap(),
        &Poll::new().unwrap(),
    );
    assert!(dialog.details.open());
    assert_eq!(dialog.focus, 0);
    dialog.details.settle();
    dialog.details.toggle(100, 0);
    let closed = render(&dialog, &feedback);
    let release = hit(&dialog, &closed);
    assert!(release == PointerHit::Text);
    assert_eq!(feedback.button(release, false, 100).1, None);
    assert!(dialog.can_submit());
    assert!(dialog.outcome == Outcome::Open);
}

#[test]
fn can_submit_allows_empty_answer_for_active_prompt() {
    let mut dialog = prompt();
    dialog.answer.clear();
    assert!(dialog.can_submit());

    dialog.prompt = None;
    assert!(!dialog.can_submit());
}

#[test]
fn escape_closes_the_account_list_before_it_cancels_the_request() {
    let mut dialog = prompt();
    dialog.request.challenge.users = ["one", "two", "three"]
        .map(|name| Account {
            uid: 1000,
            login: name.into(),
            display: name.into(),
        })
        .into();
    dialog.picker = Some(0);

    let layout = render(&dialog, &PointerFeedback::default());
    let signals = SignalWatch::new().unwrap();
    let poll = Poll::new().unwrap();
    let press = |dialog: &mut Dialog, key, mods| {
        let event = KeyEvent {
            key,
            sym: 0,
            text: None,
            mods,
            repeated: false,
        };
        dialog.input(Input::Key(event), &layout, &signals, &poll);
    };

    press(&mut dialog, KEY_TAB, KeyMods::SHIFT);
    assert_eq!(dialog.picker, Some(2), "Shift+Tab goes back");
    press(&mut dialog, KEY_TAB, KeyMods::NONE);
    assert_eq!(dialog.picker, Some(0));

    press(&mut dialog, KEY_ESC, KeyMods::NONE);
    assert!(dialog.picker.is_none() && dialog.outcome == Outcome::Open);
    assert!(dialog.can_submit() && !dialog.answer.is_empty());

    // Space belongs to the answer there and presses the control anywhere else.
    press(&mut dialog, KEY_SPACE, KeyMods::NONE);
    assert!(dialog.can_submit() && dialog.picker.is_none());
    dialog.focus = 1;
    press(&mut dialog, KEY_SPACE, KeyMods::NONE);
    assert_eq!(dialog.picker, Some(0));
    press(&mut dialog, KEY_SPACE, KeyMods::NONE);
    assert!(dialog.picker.is_none() && dialog.focus == 2);

    press(&mut dialog, KEY_ESC, KeyMods::NONE);
    assert!(dialog.outcome == Outcome::Cancelled);
}

#[test]
fn overflow_details_page_by_pointer_and_keyboard() {
    let mut dialog = prompt();
    dialog.request.challenge.details = (1..=16).map(|i| format!("Detail {i}")).collect();
    dialog.details.toggle(0, 0);
    let layout = render(&dialog, &PointerFeedback::default());
    let (x, y) = layout.next_page.center();
    let signals = SignalWatch::new().unwrap();
    let poll = Poll::new().unwrap();
    assert!(dialog.hit(&layout, x.into(), y.into()) == PointerHit::Action(5));

    dialog.input(
        Input::Pointer(stilra_wlclient::PointerEvent::Button {
            button: stilra_wlclient::BUTTON_LEFT,
            pressed: true,
            x: x.into(),
            y: y.into(),
        }),
        &layout,
        &signals,
        &poll,
    );
    assert_eq!(dialog.detail_rows().nth(2), Some("Detail 9"));
    dialog.input(
        Input::Key(KeyEvent {
            key: stilra_input::keys::KEY_DOWN,
            sym: 0,
            text: None,
            mods: KeyMods::NONE,
            repeated: false,
        }),
        &layout,
        &signals,
        &poll,
    );
    assert_eq!(dialog.detail_rows().last(), Some("Detail 16"));
    assert!(dialog.can_submit());
}
