//! Seat state owned by the compositor root (`State.seat`): devices, keyboard
//! map and modifiers, pressed keys and buttons, pointer focus and key routes.

use std::fs::File;

use wayland_server::protocol::wl_pointer::WlPointer;

pub struct Seat {
    pub keyboards: Vec<super::Keyboard>,
    pub pointers: Vec<WlPointer>,
    pub(crate) touches: Vec<super::input_devices::touch::Touch>,
    pub(crate) tablets: crate::handlers::tablet::Tablets,
    pub(crate) devices: super::input_devices::Devices,
    pub(crate) gestures: crate::handlers::pointer_gestures::Gestures,
    pub(crate) fake_input: Option<super::input_devices::source::FakeDevices>,
    pub keymap: File,
    pub keymap_size: u32,
    pub(crate) keyboard_layouts: Option<super::layouts::Layouts>,
    /// Last group from the backend or a virtual keyboard.
    pub(crate) source_keyboard_group: u32,
    pub mods: [u32; 4],
    pub(crate) caps_initialized: bool,
    pub pressed: [bool; 768],
    pub pressed_button: Option<(u32, u32, u32)>,
    pub(crate) grab_press: Option<crate::handlers::dnd_grab::Press>,
    pub(crate) pointer_focus: crate::pointer::PointerFocus,
    pub routes: [super::KeyRoute; 768],
    pub keys: wm_core::config::Keys,
    pub binding_mod: u32,
}

impl Seat {
    pub(crate) fn new(keymap: File, keymap_size: u32, binding_mod: u32) -> Self {
        Self {
            keyboards: vec![],
            pointers: vec![],
            touches: vec![],
            tablets: Default::default(),
            devices: Default::default(),
            gestures: Default::default(),
            fake_input: None,
            keymap,
            keymap_size,
            keyboard_layouts: None,
            source_keyboard_group: 0,
            mods: [0; 4],
            caps_initialized: false,
            pressed: [false; 768],
            pressed_button: None,
            grab_press: None,
            pointer_focus: Default::default(),
            routes: [super::KeyRoute::Focus; 768],
            keys: Default::default(),
            binding_mod,
        }
    }
}
