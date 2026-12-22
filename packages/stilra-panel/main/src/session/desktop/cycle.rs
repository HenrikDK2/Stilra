//! A click gives the panel keyboard focus before the button is released.
//! Keep the previous window's opening sequence for that one dock click.

use super::{Desktop, Toplevel};
use crate::rail::widgets::Rail;
use stilra_wlclient::{BUTTON_LEFT, PointerEvent};

impl Rail {
    pub(crate) fn cancel_dock_press(&mut self) {
        self.pressed_window = None;
    }

    pub(crate) fn track_dock_press(
        &mut self,
        event: PointerEvent,
        desktop: &Desktop,
    ) -> Option<u64> {
        match event {
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed: true,
                x,
                y,
            } => {
                self.pressed_window = self
                    .hit(x.floor() as i32, y.floor() as i32)
                    .and_then(|index| self.app_at(index))
                    .and_then(|app| desktop.active_sequence(&app.ids));
            }
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed: false,
                ..
            } => return self.pressed_window.take(),
            PointerEvent::Leave => self.cancel_dock_press(),
            _ => {}
        }
        None
    }
}

impl Desktop {
    pub fn cycle_app(&self, ids: &[String], forward: bool, origin: Option<u64>) {
        if let Some(target) = self.cycle_target(ids, forward, origin)
            && let Some(handle) = &target.handle
        {
            self.activate_window(handle);
        }
    }

    // Done is per window, so active flags may overlap until the next event.
    fn active_sequence(&self, ids: &[String]) -> Option<u64> {
        self.windows
            .values()
            // perf-ok: small bounded `ids`; linear scan beats building an index
            .filter(|w| w.active && ids.contains(&w.app))
            .map(|w| w.seq)
            .min()
    }

    fn cycle_target(
        &self,
        ids: &[String],
        forward: bool,
        origin: Option<u64>,
    ) -> Option<&Toplevel> {
        // A newer activation wins. An absent or regrouped anchor starts at the first window.
        let anchor = self
            .active_sequence(ids)
            .or_else(|| origin.filter(|_| !self.windows.values().any(|w| w.active)));
        let Some(active) = anchor.filter(|seq| self.matching_windows(ids).any(|w| w.seq == *seq))
        else {
            return self.matching_windows(ids).min_by_key(|w| w.seq);
        };

        // Prefer the nearest window in the requested direction, then wrap.
        if forward {
            self.matching_windows(ids)
                .min_by_key(|w| (w.seq <= active, w.seq))
        } else {
            self.matching_windows(ids)
                .max_by_key(|w| (w.seq < active, w.seq))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Screen,
        input::keyboard,
        rail::rail_actions::{self, RailAction},
        rail::widgets::Plan,
        status::providers::Demo,
    };
    use std::os::unix::net::UnixStream;
    use stilra_desktop::AppGroup;
    use stilra_wlclient::KeyEvent;
    use wayland_client::{Connection, Proxy, backend::ObjectId};

    fn fixture() -> (Desktop, Rail) {
        let (client, _server) = UnixStream::pair().unwrap();
        let connection = Connection::from_socket(client).unwrap();
        let mut desktop = Desktop::default();
        for (key, seq) in [(ObjectId::null(), 2), (connection.display().id(), 7)] {
            desktop.windows.insert(
                key,
                Toplevel {
                    app: "browser".into(),
                    seq,
                    active: seq == 2,
                    ..Default::default()
                },
            );
        }
        let app = AppGroup {
            key: "browser".into(),
            name: "Browser".into(),
            ids: vec!["browser".into()],
            installed: false,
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
            let from = desktop.windows.values().find(|w| w.active).unwrap().seq;
            rail.track_dock_press(button(&rail, true), &desktop);
            for w in desktop.windows.values_mut() {
                w.active = false;
            }
            let origin = rail.track_dock_press(button(&rail, false), &desktop);
            let Some(RailAction::Activate(group, anchor)) = rail_actions::primary(&rail, 0, origin)
            else {
                panic!("expected dock activation")
            };
            let next = desktop.cycle_target(&group, true, anchor).unwrap().seq;
            assert_eq!(next, if from == 2 { 7 } else { 2 });
            assert_eq!(desktop.cycle_target(&ids, false, anchor).unwrap().seq, next);
            assert!(
                rail.track_dock_press(button(&rail, false), &desktop)
                    .is_none()
            );
            for w in desktop.windows.values_mut() {
                w.active = w.seq == next;
            }
        }
    }

    #[test]
    fn newer_focus_and_removal_override_the_press() {
        let (mut desktop, _) = fixture();
        let ids = ["browser".into()];
        for w in desktop.windows.values_mut() {
            w.active = w.seq == 7;
        }
        assert_eq!(desktop.cycle_target(&ids, true, Some(2)).unwrap().seq, 2);
        desktop.windows.remove(&ObjectId::null());
        for w in desktop.windows.values_mut() {
            w.active = false;
        }
        assert_eq!(desktop.cycle_target(&ids, true, Some(2)).unwrap().seq, 7);
        desktop.windows.clear();
        assert!(desktop.cycle_target(&ids, true, Some(2)).is_none());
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
        windows[1].handle = Some(crate::session::desktop::WindowHandle::inert(
            connection.backend().downgrade(),
        ));
        screen.previews = Some(crate::rail::previews::Previews::new(
            "browser".into(),
            windows,
        ));
        screen.detail = Some(crate::dashboard::popup::Detail::Previews(0));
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
        desktop.windows.insert(
            third.clone(),
            Toplevel {
                app: "browser".into(),
                seq: 10,
                active: true,
                ..Default::default()
            },
        );
        let ids = ["browser".into()];
        rail.track_dock_press(button(&rail, true), &desktop);
        assert_eq!(
            rail.track_dock_press(button(&rail, false), &desktop),
            Some(2)
        );
        assert_eq!(desktop.cycle_target(&ids, true, None).unwrap().seq, 7);
        assert_eq!(desktop.cycle_target(&ids, false, None).unwrap().seq, 10);
        desktop.windows.get_mut(&ObjectId::null()).unwrap().active = false;
        assert_eq!(desktop.cycle_target(&ids, true, None).unwrap().seq, 2);
        desktop.windows.get_mut(&third).unwrap().app = "other".into();
        assert_eq!(desktop.cycle_target(&ids, true, Some(2)).unwrap().seq, 2);
    }
}
