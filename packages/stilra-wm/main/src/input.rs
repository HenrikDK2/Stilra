use crate::state::State;
pub(crate) mod caps;
pub(crate) mod commands;
pub(crate) use wm_input::cursor_theme;
pub(crate) mod focus;
pub(crate) mod input_devices;
pub(crate) mod key_delivery;
mod key_event;
pub(crate) mod keymap;
pub(crate) mod keys;
#[cfg(feature = "unit-tests")]
pub(crate) use keymap::sealed_us_keymap;
pub(crate) mod layouts;
pub(crate) mod ownership;
mod pass;
pub(crate) mod pointer;
pub(crate) mod pointer_gestures;
pub(crate) mod virtual_input;

use wm_core::config::Combo;
pub use wm_input::keyboard::release_window;
pub use wm_input::{KeyRoute, Keyboard};

/// Pass routing, implemented in `pass`.
trait PassState {
    fn release_pass(&mut self, time: u32, key: u32, before: [u32; 4]);

    fn pass_press(&mut self, time: u32, combo: Combo, bound: bool, before: [u32; 4]) -> bool;
}
