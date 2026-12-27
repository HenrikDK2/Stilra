//! Seat state owned by the compositor root (`State.seat`): devices, keyboard
//! map and modifiers, pressed keys and buttons, pointer focus and key routes.
//! `handlers` holds the protocol-handler parts the root defines itself.

use std::fs::File;

use wayland_server::protocol::wl_pointer::WlPointer;

use crate::{
    devices::Devices, focus::PointerFocus, keyboard::KeyRoute, keyboard::Keyboard,
    layouts::Layouts, source::FakeDevices, touch::Touch,
};

pub struct Seat<H> {
    pub keyboards: Vec<Keyboard>,
    pub pointers: Vec<WlPointer>,
    pub touches: Vec<Touch>,
    pub devices: Devices,
    /// Fake devices of `WM_TEST_EVDEV` (flows).
    pub fake_input: Option<FakeDevices>,
    pub keymap: File,
    pub keymap_size: u32,
    pub(crate) caps_action: u32,
    pub keyboard_layouts: Option<Layouts>,
    /// Last group from the backend or a virtual keyboard.
    pub source_keyboard_group: u32,
    pub mods: [u32; 4],
    pub caps_initialized: bool,
    pub pressed: [bool; 768],
    pub pressed_button: Option<(u32, u32, u32)>,
    pub pointer_focus: PointerFocus,
    pub routes: [KeyRoute; 768],
    pub keys: wm_settings::config::Keys,
    pub binding_mod: u32,
    /// Seat parts owned by the root's protocol handlers (tablets, gestures, grabs).
    pub handlers: H,
}

impl<H> Seat<H> {
    pub fn new(keymap: File, keymap_size: u32, binding_mod: u32, handlers: H) -> Self {
        Self {
            keyboards: vec![],
            pointers: vec![],
            touches: vec![],
            devices: Devices::default(),
            fake_input: None,
            keymap,
            keymap_size,
            keyboard_layouts: None,
            caps_action: 0,
            source_keyboard_group: 0,
            mods: [0; 4],
            caps_initialized: false,
            pressed: [false; 768],
            pressed_button: None,
            pointer_focus: PointerFocus::default(),
            routes: [KeyRoute::Focus; 768],
            keys: wm_settings::config::Keys::default(),
            binding_mod,
            handlers,
        }
    }

    /// The configured main modifier.
    pub fn binding(&self) -> wm_core_api::keymap::Mods {
        wm_core_api::keymap::Mods::from_xkb(self.binding_mod)
    }
}
