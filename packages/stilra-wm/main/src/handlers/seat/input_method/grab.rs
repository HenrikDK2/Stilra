//! `zwp_input_method_keyboard_grab_v2`: while the input method holds a grab, key events go
//! to it instead of the focused client. It sends the keys it does not use back through its
//! virtual keyboard, which bypasses the grab. Compositor shortcuts still run first.

use super::*;
use crate::input::keymap::KeymapState as _;
use std::os::fd::AsFd;
use wayland_server::protocol::wl_keyboard::{KeyState, KeymapFormat};

use wm_capture::policy::access::can_use_method;

/// Whether the grab may see new key presses and modifier state: never while the session is
/// locked (the lock client alone sees keys), and only for an enabled text input.
fn live(locked: bool, text_input_active: bool) -> bool {
    !locked && text_input_active
}

/// The input method's keyboard grab, as the key pipeline drives it.
pub(crate) trait ImeGrab {
    /// The method's virtual keyboard forwards a separate stream after its grab.
    fn ime_forwarding(&self, keyboard: &wayland_server::backend::ObjectId) -> bool;

    fn ime_grab_keymap(&self);

    fn ime_grab_repeat(&self);

    /// Sends a key to the grab. Returns whether it consumed the event.
    fn ime_grab_key(&mut self, time: u32, key: u32, down: bool, before: [u32; 4]) -> bool;

    /// Modifier state changed: the grab needs it to interpret keys.
    fn ime_grab_modifiers(&mut self);

    /// Marks the next keyboard events as coming from the input method's virtual keyboard.
    fn ime_keyboard_source(&mut self, keyboard: &wayland_server::backend::ObjectId);

    fn ime_keyboard_source_done(&mut self);
}

/// The grab request of the input method protocol object.
pub(super) trait ImeGrabBind {
    fn ime_grab(
        &mut self,
        init: &mut DataInit<'_, State>,
        keyboard: New<grab_object::ZwpInputMethodKeyboardGrabV2>,
    );
}

trait ImeGrabParts {
    fn ime_grab_live(&self) -> bool;

    fn ime_grab_modifiers_now(&mut self);
}

impl ImeGrabParts for State {
    #[inline]
    fn ime_grab_live(&self) -> bool {
        live(
            self.session.greeter || self.session.lock.locked(),
            self.ime.active.is_some(),
        )
    }

    fn ime_grab_modifiers_now(&mut self) {
        let Some(object) = self.ime.grab.active() else {
            return;
        };

        let [depressed, latched, locked, group] = self.seat.mods;
        object.modifiers(self.serial, depressed, latched, locked, group);
    }
}

impl ImeGrabBind for State {
    fn ime_grab(
        &mut self,
        init: &mut DataInit<'_, Self>,
        keyboard: New<grab_object::ZwpInputMethodKeyboardGrabV2>,
    ) {
        let grab = init.init(keyboard, Data(()));
        let (file, size) = self.active_keymap();
        grab.keymap(KeymapFormat::XkbV1, file.as_fd(), size);
        let (rate, delay) = self.seat.devices.repeat();
        grab.repeat_info(rate as i32, delay as i32);

        // A newer grab replaces the old one.
        self.ime.grab.object = Some(grab);
        self.ime.grab.pressed = [0; 12];
        self.ime_grab_modifiers();
    }
}

impl ImeGrab for State {
    #[inline]
    fn ime_forwarding(&self, keyboard: &wayland_server::backend::ObjectId) -> bool {
        self.ime_grab_live()
            && self.ime.is_method_client(keyboard)
            && self
                .ime
                .grab
                .object
                .as_ref()
                .is_some_and(|object| object.is_alive() && can_use_method(object))
    }

    fn ime_grab_keymap(&self) {
        if let Some(grab) = &self.ime.grab.object
            && can_use_method(grab)
        {
            let (file, size) = self.active_keymap();
            grab.keymap(KeymapFormat::XkbV1, file.as_fd(), size);
        }
    }

    fn ime_grab_repeat(&self) {
        if let Some(grab) = &self.ime.grab.object
            && can_use_method(grab)
        {
            let (rate, delay) = self.seat.devices.repeat();
            grab.repeat_info(rate as i32, delay as i32);
        }
    }

    #[inline]
    fn ime_grab_key(&mut self, time: u32, key: u32, down: bool, before: [u32; 4]) -> bool {
        let slot = (key as usize / 64, 1u64 << (key % 64));
        let live = self.ime_grab_live();
        let grab = &mut self.ime.grab;
        let Some(object) = grab
            .object
            .as_ref()
            .filter(|object| object.is_alive() && can_use_method(*object))
            .cloned()
        else {
            return false;
        };

        // A press needs a live grab; the release of a key the grab already saw still goes to it.
        if down && (!live || grab.bypass) {
            return false;
        }

        // A release of a key the focused client saw pressed goes to the client.
        if !down && grab.pressed[slot.0] & slot.1 == 0 {
            return false;
        }

        if down {
            grab.pressed[slot.0] |= slot.1;
        } else {
            grab.pressed[slot.0] &= !slot.1;
        }

        self.serial = self.serial.wrapping_add(1);

        if down {
            // Catch up after inactivity, without exposing this key's result yet.
            let [depressed, latched, locked, group] = before;
            object.modifiers(self.serial, depressed, latched, locked, group);
        }

        let state = if down {
            KeyState::Pressed
        } else {
            KeyState::Released
        };
        object.key(self.serial, time, key, state);
        if before != self.seat.mods {
            let [depressed, latched, locked, group] = self.seat.mods;
            object.modifiers(self.serial, depressed, latched, locked, group);
        }

        true
    }

    #[inline]
    fn ime_grab_modifiers(&mut self) {
        if self.ime_grab_live() {
            self.ime_grab_modifiers_now();
        }
    }

    #[inline]
    fn ime_keyboard_source(&mut self, keyboard: &wayland_server::backend::ObjectId) {
        self.ime.grab.bypass = self.ime.is_method_client(keyboard);
    }

    #[inline]
    fn ime_keyboard_source_done(&mut self) {
        self.ime.grab.bypass = false;
    }
}

requests!(grab_object::ZwpInputMethodKeyboardGrabV2);

#[cfg(feature = "unit-tests")]
mod tests {
    use super::live;

    #[stilra_unit::test]
    fn grab_is_dead_while_locked_or_without_text_input() {
        assert!(live(false, true));
        assert!(
            !live(true, true),
            "locked session must not feed the IME grab"
        );
        assert!(!live(false, false), "no enabled text input");
        assert!(!live(true, false));
    }
}
