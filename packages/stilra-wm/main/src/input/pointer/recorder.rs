//! Some native Wayland apps accept only keyboard events while recording a shortcut.
//! Deliver the substitute keys directly to the focused client, never to key rules,
//! global listeners, or the Xwayland seat.

use crate::capture::share::shortcuts::ShortcutOwners as _;
use crate::handlers::input_lock::SeatInputLockState as _;
use crate::input::pointer::PointerEventStateLocal as _;
use crate::render::overview::input::OverviewInputState as _;
use crate::state::State;
use crate::window_management::window::WindowSurface as _;
use stilra_input::keys::{BTN_EXTRA, BTN_SIDE, KEY_F13, KEY_F14};
use wayland_server::Resource;
use wayland_server::protocol::wl_keyboard::KeyState;

pub(super) trait PointerRecorderStateParent {
    fn recorder_held(&mut self, time: u32, button: u32, down: bool) -> bool;

    fn press_recorder(&mut self, time: u32, button: u32) -> bool;
}

impl PointerRecorderStateParent for State {
    fn recorder_held(&mut self, time: u32, button: u32, down: bool) -> bool {
        if !matches!(button, BTN_SIDE | BTN_EXTRA) {
            return false;
        }

        let index = (button - BTN_SIDE) as usize;
        if !self.seat.handlers.recorder.holds(index) {
            return false;
        }

        if !down {
            if self.seat.handlers.recorder.release(index) {
                self.serial = self.serial.wrapping_add(1);
                self.recorder_key(time, button, KeyState::Released);
            }
            self.seat.pointer_focus.buttons_held =
                self.seat.pointer_focus.buttons_held.saturating_sub(1);
            if self.drag.is_none() && self.selection.drag_drop.is_none() {
                self.overview_resume_pointer();
                self.route_pointer(time, false, None);
            }
        }

        true
    }

    fn press_recorder(&mut self, time: u32, button: u32) -> bool {
        if !matches!(button, BTN_SIDE | BTN_EXTRA)
            || self.drag.is_some()
            || self.selection.drag_drop.is_some()
            || self.shortcuts_inhibited()
            || self.focused != self.pointer.hover.over
        {
            return false;
        }
        let Some(surface) = self.surfaces.iter().find(|s| {
            Some(&s.obj) == self.focused.as_ref()
                && s.window.toplevel.is_some()
                && s.x.client.is_none()
        }) else {
            return false;
        };
        let window = surface.window();
        let enabled = self
            .style
            .apps
            .iter()
            .rev()
            .filter(|app| window.matches(&app.pattern))
            .find_map(|app| app.side_button_keys)
            .unwrap_or(false);
        if !enabled {
            return false;
        }

        self.focused_shortcut_button(time, button);
        self.seat
            .handlers
            .recorder
            .capture((button - BTN_SIDE) as usize);
        self.recorder_key(time, button, KeyState::Pressed);

        true
    }
}

trait PointerRecorderStateLocal {
    fn recorder_key(&self, time: u32, button: u32, state: KeyState);
}

impl PointerRecorderStateLocal for State {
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
