//! Some native Wayland apps accept only keyboard events while recording a shortcut.
//! Deliver the substitute keys directly to the focused client, never to key rules,
//! global listeners, or the Xwayland seat.

use crate::state::State;
use wayland_server::{Resource, protocol::wl_keyboard::KeyState};

const BTN_SIDE: u32 = 0x113;
const BTN_EXTRA: u32 = 0x114;
const KEY_F13: u32 = 183;
const KEY_F14: u32 = 184;

#[derive(Default)]
enum Route {
    #[default]
    Pointer,
    Key,
    ReleasedOnLeave,
}

#[derive(Default)]
pub(in crate::input) struct Recorder([Route; 2]);

impl Recorder {
    pub(in crate::input) fn leave(&mut self) {
        // wl_keyboard.leave releases all keys. Swallow the eventual button up,
        // even if focus has returned to the original surface by then.
        for route in &mut self.0 {
            if matches!(route, Route::Key) {
                *route = Route::ReleasedOnLeave;
            }
        }
    }
}

impl State {
    pub(super) fn recorder_held(&mut self, time: u32, button: u32, down: bool) -> bool {
        if !matches!(button, BTN_SIDE | BTN_EXTRA) {
            return false;
        }

        let route = &mut self.seat.handlers.recorder.0[(button - BTN_SIDE) as usize];
        if matches!(route, Route::Pointer) {
            return false;
        }

        if !down {
            if matches!(std::mem::take(route), Route::Key) {
                self.serial = self.serial.wrapping_add(1);
                self.recorder_key(time, button, KeyState::Released);
            }
            self.seat.pointer_focus.buttons_held =
                self.seat.pointer_focus.buttons_held.saturating_sub(1);
            if self.drag.is_none() && self.drag_drop.is_none() {
                self.overview_resume_pointer();
                self.route_pointer(time, false, None);
            }
        }

        true
    }

    pub(super) fn press_recorder(&mut self, time: u32, button: u32) -> bool {
        if !matches!(button, BTN_SIDE | BTN_EXTRA)
            || self.drag.is_some()
            || self.drag_drop.is_some()
            || self.shortcuts_inhibited()
            || self.focused != self.hover.over
        {
            return false;
        }
        let Some(surface) = self.surfaces.iter().find(|s| {
            Some(&s.obj) == self.focused.as_ref() && s.top.is_some() && s.x.client.is_none()
        }) else {
            return false;
        };
        let window = surface.window();
        let enabled = self
            .apps
            .iter()
            .rev()
            .filter(|app| window.matches(&app.pattern))
            .find_map(|app| app.side_button_keys)
            // Wayland has no acknowledgement for an ignored pointer button.
            // Match the native Discord app ID only, never a window title.
            .unwrap_or_else(|| {
                window
                    .app_id
                    .is_some_and(|id| id.eq_ignore_ascii_case("discord"))
            });
        if !enabled {
            return false;
        }

        self.focused_shortcut_button(time, button);
        self.seat.handlers.recorder.0[(button - BTN_SIDE) as usize] = Route::Key;
        self.recorder_key(time, button, KeyState::Pressed);

        true
    }

    fn recorder_key(&self, time: u32, button: u32, state: KeyState) {
        let Some(focus) = &self.focused else {
            return;
        };
        let key = if button == BTN_SIDE { KEY_F13 } else { KEY_F14 };
        for keyboard in &self.seat.keyboards {
            if keyboard.object.id().same_client_as(&focus.id()) {
                keyboard.object.key(self.serial, time, key, state);
            }
        }
    }
}
