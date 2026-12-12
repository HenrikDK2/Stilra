//! Release only the input held by devices that lost permission or went away.
use crate::{capture::policy::access, state::State};
use std::fs::File;
use wayland_protocols_misc::zwp_virtual_keyboard_v1::server::zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1 as Keyboard;
use wayland_protocols_wlr::virtual_pointer::v1::server::zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1 as Pointer;
use wayland_server::{Resource, protocol::wl_pointer::ButtonState};

#[derive(Default)]
pub(crate) struct VirtualInput {
    keys: Vec<(u32, Keyboard)>,
    buttons: Vec<(u32, Pointer)>,
    modifiers: Option<(Keyboard, [u32; 4])>,
    keymap: Option<(Keyboard, File, u32)>,
}

#[derive(Clone, Copy)]
pub(crate) enum Refresh {
    Disconnected,
    Policy,
    Lock,
}

impl Refresh {
    fn expires(&self, device: &impl Resource) -> bool {
        match self {
            Self::Disconnected => !device.is_alive(),
            Self::Policy => !device.client().as_ref().is_some_and(access::virtual_input),
            Self::Lock => true,
        }
    }
}

// One owner per Linux input code. Do not let a late release from a previous
// virtual device affect a physical key or another device's press.
fn update<T: Clone + Eq>(held: &mut Vec<(u32, T)>, device: &T, code: u32, down: bool) -> bool {
    if code >= 768 {
        return false;
    }
    if down {
        if held.iter().any(|(key, _)| *key == code) {
            return false;
        }
        held.push((code, device.clone()));
        true
    } else if let Some(i) = held
        .iter()
        .position(|(key, owner)| *key == code && owner == device)
    {
        held.swap_remove(i);
        true
    } else {
        false
    }
}

impl State {
    pub(super) fn virtual_key(&mut self, device: &Keyboard, time: u32, key: u32, down: bool) {
        if down && self.seat.pressed.get(key as usize) == Some(&true) {
            return;
        }
        if update(
            &mut self.seat.handlers.virtual_input.keys,
            device,
            key,
            down,
        ) {
            self.key(time, key, down);
        }
    }

    pub(super) fn virtual_button(
        &mut self,
        device: &Pointer,
        time: u32,
        button: u32,
        state: ButtonState,
    ) {
        let down = state == ButtonState::Pressed;
        if update(
            &mut self.seat.handlers.virtual_input.buttons,
            device,
            button,
            down,
        ) {
            self.pointer_button(time, button, state);
        }
    }

    pub(super) fn virtual_modifiers(&mut self, device: &Keyboard, mods: [u32; 4]) {
        let saved = &mut self.seat.handlers.virtual_input.modifiers;
        let original = saved
            .as_ref()
            .map_or(self.seat.mods, |(_, original)| *original);
        *saved = Some((device.clone(), original));
        self.source_modifiers(mods);
    }

    pub(super) fn virtual_keymap(&mut self, device: &Keyboard, file: File, size: u32) {
        let saved = &mut self.seat.handlers.virtual_input.keymap;
        if let Some((owner, ..)) = saved {
            *owner = device.clone();
        } else {
            let Ok(original) = self.seat.keymap.try_clone() else {
                return;
            };
            *saved = Some((device.clone(), original, self.seat.keymap_size));
        }
        self.set_keymap(file, size);
    }

    pub(crate) fn refresh_virtual_input(&mut self, reason: Refresh) {
        let devices = &self.seat.handlers.virtual_input;
        if devices.keys.is_empty()
            && devices.buttons.is_empty()
            && devices.modifiers.is_none()
            && devices.keymap.is_none()
        {
            return;
        }
        let seen = self.idle.input_seen;
        let mut held = std::mem::take(&mut self.seat.handlers.virtual_input);
        if held
            .modifiers
            .as_ref()
            .is_some_and(|(device, _)| reason.expires(device))
            && let Some((_, original)) = held.modifiers.take()
        {
            self.source_modifiers(self.seat.restore_modifiers(original));
        }
        held.keys.retain(|(key, device)| {
            if !reason.expires(device) {
                return true;
            }
            if self.seat.pressed[*key as usize] {
                self.ime_keyboard_source(&device.id());
                self.key(0, *key, false);
                self.ime_keyboard_source_done();
            }
            false
        });
        held.buttons.retain(|(button, device)| {
            if !reason.expires(device) {
                return true;
            }
            self.pointer_button(0, *button, ButtonState::Released);
            false
        });
        if held
            .keymap
            .as_ref()
            .is_some_and(|(device, ..)| reason.expires(device))
            && let Some((_, original, size)) = held.keymap.take()
        {
            self.set_keymap(original, size);
        }
        self.seat.handlers.virtual_input = held;
        self.idle.input_seen = seen;
    }
}
