#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]
use super::*;
use std::time::Instant;
fn session() -> Session {
    Session {
        id: 1,
        app: "Sharing".into(),
        direct: false,
        source: "screen".into(),
        size: (1, 1),
        started: Instant::now(),
        paused: false,
        viewers: vec![],
    }
}
#[test]
fn minute_during_saved_press_preserves_action() {
    let mut capture = Capture::default();
    capture.sessions = vec![session()];
    capture.test_tick_on_press = true;
    let (x, y) = capture.popover().buttons.last().unwrap().rect.center();
    capture.point(Some((x, y)));
    capture.button(true, x, y);
    assert!(capture.popover.is_none());
    capture.button(false, x, y);
    assert!(capture.page == Page::Saved);
}
#[test]
fn sharing_heading_has_distinct_role() {
    let page = Popover::sessions(&[session()], 1, Instant::now());
    assert!(page.lines[0].tone != page.lines[2].tone);
}
#[test]
fn saved_keyboard_tip_follows_row() {
    let page = Popover::saved(&[Grant {
        id: "a".into(),
        label: "name".into(),
        app_key: "app".into(),
        mode: 1,
    }]);
    let line = page.button_line(1);
    assert_eq!(line.map(|line| line.text.as_str()), Some("name"));
}
#[test]
fn saved_keyboard_reveals_last_row() {
    let mut capture = Capture::default();
    capture.page = Page::Saved;
    capture.grants = (0..20)
        .map(|id| Grant {
            id: id.to_string(),
            label: "name".into(),
            app_key: "app".into(),
            mode: 1,
        })
        .collect();
    let mut screen = crate::Screen::default();
    screen.detail = Some(crate::dashboard::popup::Detail::Live);
    screen.logical = (72, 540);
    let mut text = stilra_ui::Text::new("Inter", "monospace");
    screen.popup_size(&mut capture, &mut text);
    capture.key(stilra_wlclient::KeyEvent {
        key: stilra_input::keys::KEY_UP,
        sym: 0,
        text: None,
        mods: Default::default(),
        repeated: false,
    });
    let last = capture.popover().buttons.last().unwrap().rect;
    assert!(last.bottom() <= 540);
    let (x, y) = last.center();
    assert_eq!(capture.popover().hit(x, y), Some(20));
}
