//! `zwp_input_method_keyboard_grab_v2`: while the input method holds a grab, key events go
//! to it instead of the focused client. It sends the keys it does not use back through its
//! virtual keyboard, which bypasses the grab. Compositor shortcuts still run first.

use super::*;
use std::os::fd::AsFd;
use wayland_server::protocol::wl_keyboard::{KeyState, KeymapFormat};

#[derive(Default)]
pub(super) struct Grab {
    object: Option<grab_object::ZwpInputMethodKeyboardGrabV2>,
    /// Keys whose press went to the grab: their release goes there too.
    pressed: [u64; 12],
    /// The key comes from the input method's own virtual keyboard.
    pub(super) bypass: bool,
}

impl Grab {
    fn active(&self) -> Option<&grab_object::ZwpInputMethodKeyboardGrabV2> {
        self.object
            .as_ref()
            .filter(|grab| grab.is_alive() && !self.bypass)
    }
}

impl State {
    pub(super) fn ime_grab(
        &mut self,
        init: &mut DataInit<'_, Self>,
        keyboard: New<grab_object::ZwpInputMethodKeyboardGrabV2>,
    ) {
        let grab = init.init(keyboard, ());
        let (file, size) = self.active_keymap();
        grab.keymap(KeymapFormat::XkbV1, file.as_fd(), size);

        if grab.version() >= 2 {
            grab.repeat_info(25, 600);
        }

        // A newer grab replaces the old one.
        self.ime.grab.object = Some(grab);
        self.ime.grab.pressed = [0; 12];
        self.ime_grab_modifiers();
    }

    pub(crate) fn ime_grab_keymap(&self) {
        if let Some(grab) = &self.ime.grab.object {
            let (file, size) = self.active_keymap();
            grab.keymap(KeymapFormat::XkbV1, file.as_fd(), size);
        }
    }

    /// Sends a key to the grab. Returns whether it consumed the event.
    pub(crate) fn ime_grab_key(&mut self, time: u32, key: u32, down: bool) -> bool {
        let slot = (key as usize / 64, 1u64 << (key % 64));
        let grab = &mut self.ime.grab;
        let Some(object) = grab.active().cloned() else {
            return false;
        };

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

        let state = if down {
            KeyState::Pressed
        } else {
            KeyState::Released
        };
        object.key(self.serial, time, key, state);

        true
    }

    /// Modifier state changed: the grab needs it to interpret keys.
    pub(crate) fn ime_grab_modifiers(&mut self) {
        let Some(object) = self.ime.grab.active() else {
            return;
        };

        let [depressed, latched, locked, group] = self.mods;
        object.modifiers(self.serial, depressed, latched, locked, group);
    }

    /// Marks the next keyboard events as coming from the input method's virtual keyboard.
    pub(crate) fn ime_keyboard_source(&mut self, keyboard: &wayland_server::backend::ObjectId) {
        self.ime.grab.bypass = self.ime.is_method_client(keyboard);
    }

    pub(crate) fn ime_keyboard_source_done(&mut self) {
        self.ime.grab.bypass = false;
    }
}

requests!(grab_object::ZwpInputMethodKeyboardGrabV2);
