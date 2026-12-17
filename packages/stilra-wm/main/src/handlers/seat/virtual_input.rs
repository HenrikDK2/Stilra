//! Release only the input held by devices that lost permission or went away.
use crate::{capture::policy::access, input::ownership::Source, state::State};
use std::fs::File;
use wayland_protocols_misc::zwp_virtual_keyboard_v1::server::zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1 as Keyboard;
use wayland_protocols_wlr::virtual_pointer::v1::server::zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1 as Pointer;
use wayland_server::{Resource, protocol::wl_pointer::ButtonState};

#[derive(Default)]
pub(crate) struct VirtualInput {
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
    pub(crate) fn expires(&self, device: &impl Resource) -> bool {
        match self {
            Self::Disconnected => !device.is_alive(),
            Self::Policy => !device.client().as_ref().is_some_and(access::virtual_input),
            Self::Lock => true,
        }
    }
}

impl State {
    pub(super) fn virtual_key(&mut self, device: &Keyboard, time: u32, key: u32, down: bool) {
        let id = self.trace.next_input_id();
        self.source_key(
            (time, key, down),
            Source::Keyboard(device.clone()),
            (id, None),
            None,
        );
    }

    pub(super) fn virtual_button(
        &mut self,
        device: &Pointer,
        time: u32,
        button: u32,
        state: ButtonState,
    ) {
        self.source_button((time, button, state), Source::Pointer(device.clone()), None);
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
        // opt-switch: owner=lead since=2026-12-16
        if stilra_sys::opt!("wm-cleanup-skip-empty")
            && self.seat.handlers.ownership.keys.is_empty()
            && self.seat.handlers.ownership.buttons.is_empty()
            && self.seat.handlers.virtual_input.modifiers.is_none()
            && self.seat.handlers.virtual_input.keymap.is_none()
        {
            stilra_sys::opt_active!("wm-cleanup-skip-empty");
            return;
        }
        let seen = self.idle.input_seen;
        self.retire_sources(0, |source| source.expires(reason));
        let mut held = std::mem::take(&mut self.seat.handlers.virtual_input);
        if held
            .modifiers
            .as_ref()
            .is_some_and(|(device, _)| reason.expires(device))
            && let Some((_, original)) = held.modifiers.take()
        {
            self.source_modifiers(self.seat.restore_modifiers(original));
        }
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
