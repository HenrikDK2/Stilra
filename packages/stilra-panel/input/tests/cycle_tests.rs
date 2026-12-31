//! A click gives the panel keyboard focus before the button is released.
//! Keep the previous window's opening sequence for that one dock click.

use panel_input::keyboard;
use panel_rail_tray::{
    rail_actions::{self, RailAction},
    widgets::{Plan, Rail},
};
use panel_render::Screen;
use panel_session::{Desktop, providers::Demo};
use std::os::unix::net::UnixStream;
use stilra_desktop_entries::AppGroup;
use stilra_wlclient::{BUTTON_LEFT, KeyEvent, PointerEvent};
use wayland_client::{Connection, Proxy, backend::ObjectId};

fn fixture() -> (Desktop, Rail) {
    let (client, _server) = UnixStream::pair().unwrap();
    let connection = Connection::from_socket(client).unwrap();
    let mut desktop = Desktop::default();
    for (key, seq) in [(ObjectId::null(), 2), (connection.display().id(), 7)] {
        desktop.test_insert_window(key, "browser", seq, seq == 2);
    }
    let app = AppGroup {
        key: "browser".into(),
        name: "Browser".into(),
        ids: vec!["browser".into()],
        installed: false,
        missing: None,
        bookmarked: false,
    };
    let rail = Rail::new(
        1080,
        Plan {
            numbers: vec![],
            apps: vec![app],
            ..Plan::default()
        },
        &desktop,
        &Demo,
    );
    (desktop, rail)
}

fn button(rail: &Rail, pressed: bool) -> PointerEvent {
    PointerEvent::Button {
        button: BUTTON_LEFT,
        pressed,
        x: 36.,
        y: f64::from(rail.dock_top + 22),
    }
}

#[test]
fn released_click_cycles_from_the_window_active_at_press() {
    let (mut desktop, mut rail) = fixture();
    let ids = ["browser".into()];
    for _ in 0..8 {
        let from = desktop.test_active_seq().unwrap();
        rail.track_dock_press(button(&rail, true), &desktop);
        desktop.test_set_only_active(None);
        let origin = rail.track_dock_press(button(&rail, false), &desktop);
        let Some(RailAction::Activate(group, anchor)) = rail_actions::primary(&rail, 0, origin)
        else {
            panic!("expected dock activation")
        };

        let next = desktop.cycle_target_seq(&group, true, anchor).unwrap();
        assert_eq!(next, if from == 2 { 7 } else { 2 });
        assert_eq!(desktop.cycle_target_seq(&ids, false, anchor).unwrap(), next);
        assert!(
            rail.track_dock_press(button(&rail, false), &desktop)
                .is_none()
        );
        desktop.test_set_only_active(Some(next));
    }
}

#[test]
fn newer_focus_and_removal_override_the_press() {
    let (mut desktop, _) = fixture();
    let ids = ["browser".into()];
    desktop.test_set_only_active(Some(7));
    assert_eq!(desktop.cycle_target_seq(&ids, true, Some(2)).unwrap(), 2);
    desktop.test_remove_window(&ObjectId::null());
    desktop.test_set_only_active(None);
    assert_eq!(desktop.cycle_target_seq(&ids, true, Some(2)).unwrap(), 7);
    desktop.test_clear_windows();
    assert!(desktop.cycle_target_seq(&ids, true, Some(2)).is_none());
}

#[test]
fn leave_and_drag_cancel_the_press() {
    let (desktop, mut rail) = fixture();
    rail.track_dock_press(button(&rail, true), &desktop);
    rail.track_dock_press(PointerEvent::Leave, &desktop);
    assert!(
        rail.track_dock_press(button(&rail, false), &desktop)
            .is_none()
    );
    rail.track_dock_press(button(&rail, true), &desktop);
    rail.cancel_dock_press();
    assert!(
        rail.track_dock_press(button(&rail, false), &desktop)
            .is_none()
    );
}

#[test]
fn keyboard_activation_ignores_a_held_click() {
    let (desktop, mut rail) = fixture();
    rail.track_dock_press(button(&rail, true), &desktop);
    rail.focus.set(Some(0));
    let mut screen = Screen::default();
    screen.rail = Some(rail);
    keyboard::press(
        &mut screen,
        KeyEvent {
            key: stilra_input::keys::KEY_ENTER,
            sym: 0,
            text: None,
            mods: Default::default(),
            repeated: false,
        },
        0,
    );
    assert!(matches!(
        screen.rail_actions.as_slice(),
        [RailAction::Activate(_, None)]
    ));
}

#[test]
fn preview_enter_uses_the_selected_card_instead_of_cycling() {
    let (desktop, mut rail) = fixture();
    rail.track_dock_press(button(&rail, true), &desktop);
    let mut screen = Screen::default();
    screen.rail = Some(rail);
    screen.tip_hovered(Some(0));
    let (client, _server) = UnixStream::pair().unwrap();
    let connection = Connection::from_socket(client).unwrap();
    let mut windows = desktop.app_windows(&["browser".into()]);
    // Only the second card has a handle. Enter on the first cannot close the popup.
    windows[1].handle = Some(panel_session::desktop::WindowHandle::inert(
        connection.backend().downgrade(),
    ));
    screen.previews = Some(panel_rail::previews::Previews::new(
        "browser".into(),
        windows,
    ));
    screen.detail = Some(panel_render::popup::Detail::Previews(0));
    assert!(screen.preview_key(stilra_input::keys::KEY_RIGHT, &desktop));
    assert!(screen.preview_key(stilra_input::keys::KEY_ENTER, &desktop));
    assert!(screen.previews.is_some());
    assert!(screen.preview_key(stilra_input::keys::KEY_RIGHT, &desktop));
    assert!(screen.preview_key(stilra_input::keys::KEY_ENTER, &desktop));
    assert!(screen.previews.is_none());
    assert!(screen.rail_actions.is_empty());
}

#[test]
fn overlapping_done_flags_use_opening_order_and_unrelated_focus_cancels_the_origin() {
    struct Client;
    wayland_client::delegate_noop!(Client: ignore wayland_client::protocol::wl_registry::WlRegistry);
    let (client, _server) = UnixStream::pair().unwrap();
    let connection = Connection::from_socket(client).unwrap();
    let queue = connection.new_event_queue::<Client>();
    let third = connection.display().get_registry(&queue.handle(), ()).id();
    let (mut desktop, mut rail) = fixture();
    desktop.test_insert_window(third.clone(), "browser", 10, true);
    let ids = ["browser".into()];
    rail.track_dock_press(button(&rail, true), &desktop);
    assert_eq!(
        rail.track_dock_press(button(&rail, false), &desktop),
        Some(2)
    );
    assert_eq!(desktop.cycle_target_seq(&ids, true, None).unwrap(), 7);
    assert_eq!(desktop.cycle_target_seq(&ids, false, None).unwrap(), 10);
    desktop.test_set_window_active(&ObjectId::null(), false);
    assert_eq!(desktop.cycle_target_seq(&ids, true, None).unwrap(), 2);
    desktop.test_set_window_app(&third, "other");
    assert_eq!(desktop.cycle_target_seq(&ids, true, Some(2)).unwrap(), 2);
}
