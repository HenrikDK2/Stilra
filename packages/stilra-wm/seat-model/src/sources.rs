//! One source ledger for hardware, decoded devices and authorized virtual input.

use std::fs::File;
use wayland_protocols_misc::zwp_virtual_keyboard_v1::server::zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1;
use wayland_protocols_wlr::virtual_pointer::v1::server::zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1;
use wm_input::{keyboard::KeyLane, ownership::Owners};

#[derive(Clone, PartialEq, Eq)]
pub enum Source {
    Backend,
    Routed(usize),
    Keyboard(ZwpVirtualKeyboardV1),
    Pointer(ZwlrVirtualPointerV1),
}

/// Why virtual input is checked, and so which devices lose what they hold.
#[derive(Clone, Copy)]
pub enum Refresh {
    Disconnected,
    Policy,
    Lock,
}

#[derive(Default)]
pub struct Ownership {
    pub keys: Owners<Source, KeyLane>,
    pub buttons: Owners<Source, ()>,
}

/// What virtual devices replaced, to give back when they lose it.
#[derive(Default)]
pub struct VirtualInput {
    modifiers: Option<(ZwpVirtualKeyboardV1, [u32; 4])>,
    keymap: Option<(ZwpVirtualKeyboardV1, File, u32)>,
}

impl VirtualInput {
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.modifiers.is_none() && self.keymap.is_none()
    }

    /// Makes `device` the owner of the modifiers; `current` is kept from the first owner.
    #[inline]
    pub fn hold_modifiers(&mut self, device: &ZwpVirtualKeyboardV1, current: [u32; 4]) {
        let original = self
            .modifiers
            .as_ref()
            .map_or(current, |(_, original)| *original);
        self.modifiers = Some((device.clone(), original));
    }

    /// Makes `device` the owner of the keymap. The first owner saves the keymap and size
    /// `current` returns; `false` when there is nothing to give back later.
    pub fn hold_keymap(
        &mut self,
        device: &ZwpVirtualKeyboardV1,
        current: impl FnOnce() -> Option<(File, u32)>,
    ) -> bool {
        if let Some((owner, ..)) = &mut self.keymap {
            *owner = device.clone();
        } else {
            let Some((original, size)) = current() else {
                return false;
            };

            self.keymap = Some((device.clone(), original, size));
        }

        true
    }

    /// The modifiers to restore when their owner `expired`.
    pub fn take_modifiers_if(
        &mut self,
        expired: impl FnOnce(&ZwpVirtualKeyboardV1) -> bool,
    ) -> Option<[u32; 4]> {
        self.modifiers
            .take_if(|(device, _)| expired(device))
            .map(|(_, original)| original)
    }

    /// The keymap and size to restore when their owner `expired`.
    pub fn take_keymap_if(
        &mut self,
        expired: impl FnOnce(&ZwpVirtualKeyboardV1) -> bool,
    ) -> Option<(File, u32)> {
        self.keymap
            .take_if(|(device, ..)| expired(device))
            .map(|(_, original, size)| (original, size))
    }
}
