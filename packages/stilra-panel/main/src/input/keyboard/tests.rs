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
    rail.widgets[index].kind = crate::rail::widgets::Kind::Tray(42);
    rail.layout_indicators();
    screen.focus_rail(Some(index));
    press(&mut screen, event(KEY_ENTER), 123);
    assert!(
        matches!(&screen.tray.commands[..],[crate::rail::tray::Command::Button{button:stilra_wlclient::BUTTON_LEFT,click}] if click.id==42 && click.serial==123)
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
    use crate::dashboard::{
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

pub(crate) fn test_screen() -> crate::Screen {
    use crate::rail::widgets::{Plan, Rail};
    struct Empty;
    impl crate::status::providers::Status for Empty {
        fn indicators(&self) -> [Option<crate::status::providers::Indicator>; 10] {
            [None; 10]
        }
    }
    let mut screen = crate::Screen::default();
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

#[test]
fn releasing_slider_over_workspace_ends_the_grab() {
    release_over_rail(false);
}

#[test]
fn tray_cannot_consume_a_grabbed_slider_release() {
    release_over_rail(true);
}

fn release_over_rail(tray: bool) {
    let mut screen = test_screen();
    screen.drawer = Some(crate::dashboard::drawer::View::Dashboard);
    screen.drawer_input.slider_drag = Some((0, 35));
    let rail = screen.rail.as_mut().unwrap();
    let index = if tray {
        let index = rail.tray_start();
        rail.widgets[index].kind = crate::rail::widgets::Kind::Tray(42);
        rail.layout_indicators();
        index
    } else {
        0
    };

    let (x, y) = rail.widgets[index].rect.center();
    screen.hover_rail(Some(index));
    assert_eq!(screen.rail.as_ref().unwrap().pointer.hovered(), Some(index));
    let mut panel = crate::tests::wayland::Panel::new();
    let output = crate::tests::wayland::OUTPUT;
    *panel.state.screens.get_mut(output).unwrap() = screen;
    stilra_wlclient::SeatHandler::pointer_event(
        &mut panel.state,
        crate::input::SurfaceKey {
            output,
            popup: false,
        },
        stilra_wlclient::PointerEvent::Button {
            button: stilra_wlclient::BUTTON_LEFT,
            pressed: false,
            x: x.into(),
            y: y.into(),
        },
    );

    let screen = panel.state.screens.get_mut(output).unwrap();
    assert!(screen.rail_actions.is_empty());
    assert!(screen.tray.commands.is_empty());
    assert!(screen.drawer_input.slider_drag.is_none());
    assert!(!screen.end_slider_drag());
    assert!(screen.commands.is_empty());
}
