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
    pub modifiers: Option<(ZwpVirtualKeyboardV1, [u32; 4])>,
    pub keymap: Option<(ZwpVirtualKeyboardV1, File, u32)>,
}
