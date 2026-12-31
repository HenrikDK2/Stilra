use super::*;
use crate::dashboard::details::CardFocus;
use crate::{
    dashboard::details::{
        Action, Kind, Row,
        notices::{ACTIONS, GAP, HEAD, LINE},
    },
    dashboard::drawer::{CardHit, View, slot_of},
    input::keyboard,
};
use stilra_wlclient::PointerEvent;
use stilra_wlclient::{KeyEvent, monotonic_ns, seat::ScrollSource};

fn row(kind: Kind, action: Option<Action>) -> Row {
    Row {
        label: String::new(),
        action,
        active: false,
        kind,
        icon: None,
        secured: false,
        quiet: false,
        note: "".into(),
    }
}

fn history() -> Screen {
    let mut screen = Screen::default();
    let control = Control::Notifications;
    screen.logical = (420, 334);
    screen.drawer = Some(View::Section(control));
    screen.detail = Some(Detail::Status(control));
    screen.section_motion.height = 1000;
    screen.expand.slot = slot_of(control);
    screen.options.control = Some(control);
    for id in 1..=4 {
        screen.options.rows.extend([
            row(
                Kind::Notice {
                    id,
                    height: (HEAD + LINE + ACTIONS + GAP - 8) as i16,
                    has_art: false,
                },
                None,
            ),
            row(Kind::Close, Some(Action::Dismiss(id))),
            row(Kind::Line, None),
            row(
                Kind::Button {
                    x: 0,
                    width: 40,
                    first: true,
                },
                Some(Action::Notify(id, "read".into())),
            ),
            row(
                Kind::Button {
                    x: 48,
                    width: 45,
                    first: false,
                },
                Some(Action::Reply(id)),
            ),
            row(Kind::Gap, None),
        ]);
    }
    screen
        .options
        .rows
        .push(row(Kind::Item, Some(Action::ClearAll)));
    screen.options.index_history();
    screen
}

fn finger(vertical: f64, time: u32) -> PointerEvent {
    PointerEvent::Scroll {
        vertical,
        horizontal: 0.,
        notches: (0., 0.),
        source: ScrollSource::Finger,
        stop: (false, vertical == 0.),
        mods: Default::default(),
        time,
    }
}

fn wheel() -> PointerEvent {
    PointerEvent::Scroll {
        vertical: 0.,
        horizontal: 0.,
        notches: (0., 0.5),
        source: ScrollSource::Wheel,
        stop: (false, false),
        mods: Default::default(),
        time: 0,
    }
}

fn point(screen: &Screen) -> (f64, f64) {
    let (x, y) = screen.drawer_card().unwrap().list_viewport().center();
    (x.into(), y.into())
}

#[test]
fn continuous_input_clips_partial_rows_and_pins_footer() {
    let mut screen = history();
    let before = screen.drawer_card().unwrap();
    let viewport = before.list_viewport();
    let close = before
        .rows(&screen.options)
        .find(|(i, _)| *i == 1)
        .unwrap()
        .1;
    let x = close.center().0;
    let y = viewport.y + 2;
    let position = (x.into(), y.into());
    assert!(screen.scroll_card(position, finger(12., 1)));
    let card = screen.drawer_card().unwrap();
    assert_eq!(card.clear_all(), before.clear_all());
    assert_eq!(card.overflow(&screen.options).unwrap().above, 12);
    assert_eq!(
        card.rows(&screen.options).next().unwrap().1.y,
        viewport.y - 12
    );
    assert_eq!(card.hit(&screen.options, x, viewport.y - 1), None);
    assert_eq!(screen.drawer_input.card_hit, Some(CardHit::Row(1)));
    screen.scroll_card(position, finger(2000., 11));
    let end = screen.drawer_card().unwrap();
    assert_eq!(end.overflow(&screen.options).unwrap().below, 0);
    let (x, y) = end.clear_all().unwrap().center();
    assert_eq!(end.hit(&screen.options, x, y), Some(CardHit::Row(24)));
    assert_eq!(end.hit(&screen.options, x, viewport.bottom()), None);
    assert!(end.rows(&screen.options).any(|(i, _)| i == 22));
}

#[test]
fn wheel_glides_under_stationary_pointer_and_reduced_motion_jumps() {
    let mut screen = history();
    screen.sync_history(monotonic_ns(), true);
    let card = screen.drawer_card().unwrap();
    let (x, y) = card
        .rows(&screen.options)
        .find(|(i, _)| *i == 1)
        .unwrap()
        .1
        .center();
    let position = (x.into(), y.into());
    screen.scroll_card(position, wheel());
    assert_eq!(screen.drawer_input.card_hit, Some(CardHit::Row(1)));
    let now = monotonic_ns();
    assert!(screen.sync_history(now + 16_000_000, true));
    assert!((1..36).contains(&screen.options.history.offset));
    assert!(!screen.sync_history(now + 500_000_000, true));
    assert_eq!(screen.options.history.offset, 36);
    assert_eq!(screen.drawer_input.card_hit, None);
    let mut reduced = history();
    reduced.sync_history(now, false);
    reduced.scroll_card(position, wheel());
    assert_eq!(reduced.options.history.offset, 36);
    assert!(!reduced.sync_history(now, false));
}

#[test]
fn touchpad_stop_starts_fling_and_closing_cancels_frames() {
    for animate in [true, false] {
        let mut screen = history();
        screen.sync_history(monotonic_ns(), animate);
        let point = point(&screen);
        for (i, delta) in [10., 10., 10., 0.].into_iter().enumerate() {
            screen.scroll_card(point, finger(delta, 10 * i as u32));
        }
        let now = monotonic_ns();
        assert_eq!(screen.sync_history(now + 60_000_000, animate), animate);
        assert_eq!(screen.options.history.offset > 30, animate);
        let current = screen.options.history.offset;
        screen.close_drawer();
        assert!(!screen.sync_history(now + 120_000_000, animate));
        assert_eq!(screen.options.history.offset, current);
    }
}

#[test]
fn keyboard_reveals_shared_actions_reply_and_first_close_after_scroll() {
    let mut screen = history();
    let now = monotonic_ns();
    let key = |screen: &mut Screen, key| {
        keyboard::press(
            screen,
            KeyEvent {
                key,
                sym: 0,
                text: None,
                mods: Default::default(),
                repeated: false,
            },
            0,
        )
    };
    screen.options.selected = 21;
    key(&mut screen, stilra_input::keys::KEY_DOWN);
    screen.sync_history(now, false);
    let card = screen.drawer_card().unwrap();
    let rect = card
        .rows(&screen.options)
        .find(|(i, _)| *i == 22)
        .unwrap()
        .1;
    assert!(rect.bottom() <= card.list_viewport().bottom());
    assert!(screen.options.focus == CardFocus::Row);
    screen.choose();
    screen.sync_history(now, false);
    let card = screen.drawer_card().unwrap();
    let entry = card.entry(&screen.options).unwrap();
    assert!(entry.bottom() <= card.list_viewport().bottom());
    screen.answer_reply(false);
    screen.options.focus = CardFocus::Switch;
    key(&mut screen, 15);
    screen.sync_history(now, false);
    assert_eq!(screen.options.selected, 1);
    assert_eq!(screen.options.history.offset, 0);
}

#[test]
fn history_shrink_clamps_offsets_and_removes_footer_and_pending_click() {
    let mut screen = history();
    let position = point(&screen);
    screen.scroll_card(position, finger(1000., 1));
    let before = screen.drawer_card().unwrap();
    let (x, y) = before.clear_all().unwrap().center();
    screen.hover_card(Some((x.into(), y.into())));
    screen.drawer_button(true);
    screen.options.rows.truncate(6);
    screen.options.index_history();
    assert!(!screen.sync_history(monotonic_ns(), false));
    let card = screen.drawer_card().unwrap();
    assert!(card.clear_all().is_none());
    assert!(card.overflow(&screen.options).is_none());
    assert_eq!(screen.options.history.offset, 0);
    assert_eq!(screen.drawer_input.card_hit, None);
    screen.drawer_button(false);
    assert!(screen.commands.is_empty());
}
