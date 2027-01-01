#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
fn event(key: u32) -> KeyEvent {
    KeyEvent {
        key,
        sym: 0,
        text: None,
        mods: Default::default(),
        repeated: false,
    }
}
#[test]
fn reverse_tab_skips_hidden_widgets() {
    let mut screen = test_screen();
    screen.focus_rail(Some(1));
    navigate(&mut screen, KEY_TAB, false);
    navigate(&mut screen, KEY_TAB, true);
    assert_eq!(screen.rail.as_ref().unwrap().focus.current(), Some(1));
}
#[test]
fn tray_enter_forwards_key_serial() {
    let mut screen = test_screen();
    let rail = screen.rail.as_mut().unwrap();
    let index = rail.tray_start();
    rail.widgets[index].kind = panel_rail_tray::widgets::Kind::Tray(42);
    rail.layout_indicators();
    screen.focus_rail(Some(index));
    press(&mut screen, event(KEY_ENTER), 123);
    assert!(
        matches!(&screen.tray.commands[..],[panel_rail_tray::tray::Command::Button{button:stilra_wlclient::BUTTON_LEFT,click}] if click.id==42 && click.serial==123)
    );
}
#[test]
fn equal_size_reorder_follows_workspace_number() {
    let mut screen = test_screen();
    let rail = screen.rail.as_mut().unwrap();
    rail.focus.set(Some(1));
    rail.update_desktop(&[2, 1], &Default::default(), &mut screen.dirty);
    assert_eq!(rail.focus.current(), Some(0));
    rail.update_desktop(&[3, 1], &Default::default(), &mut screen.dirty);
    assert_eq!(rail.focus.current(), None);
}
#[test]
fn audio_shift_tab_returns_to_tabs() {
    use panel_render::{
        details::{Action, Kind, Row},
        popup::{Control, Detail},
    };
    let mut screen = test_screen();
    screen.detail = Some(Detail::Status(Control::Volume));
    screen.options.control = Some(Control::Volume);
    screen.options.rows.push(Row {
        label: "Device".into(),
        kind: Kind::Item,
        action: Some(Action::Output("a".into())),
        icon: None,
        secured: false,
        quiet: false,
        note: "".into(),
        active: false,
    });
    press(&mut screen, event(KEY_TAB), 0);
    assert!(screen.options.focus == CardFocus::Row);
    press(
        &mut screen,
        KeyEvent {
            mods: stilra_wlclient::KeyMods::SHIFT,
            ..event(KEY_TAB)
        },
        0,
    );
    assert!(screen.options.focus == CardFocus::AudioTab);
    press(&mut screen, event(KEY_RIGHT), 0);
    assert!(screen.options.lists_applications());
}

pub(crate) fn test_screen() -> panel_render::Screen {
    use panel_rail_tray::widgets::{Plan, Rail};
    struct Empty;
    impl panel_session::providers::Status for Empty {
        fn indicators(&self) -> [Option<panel_session::providers::Indicator>; 10] {
            [None; 10]
        }
    }
    let mut screen = panel_render::Screen::default();
    let rail = Rail::new(
        800,
        Plan {
            numbers: vec![1, 2],
            ..Default::default()
        },
        &Default::default(),
        &Empty,
    );
    screen.dirty.resize(rail.widgets.len() + 5, false);
    screen.rail = Some(rail);
    screen
}

#[test]
fn reverse_tab_enters_rail_at_last_visible_control() {
    let mut screen = test_screen();
    navigate(&mut screen, KEY_TAB, true);
    let rail = screen.rail.as_ref().unwrap();
    assert_eq!(rail.focus.current(), Some(rail.widgets.len() - 1));
}
