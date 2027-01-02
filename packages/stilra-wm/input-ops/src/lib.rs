//! What the seat does with input events: devices, keymaps and layouts, key and pointer
//! delivery, focus, gestures and the compositor's key bindings.

#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]

pub mod hooks;
use wm_state::State;
pub mod caps;
pub mod commands;
pub mod focus;
pub mod input_devices;
pub mod key_delivery;
mod key_event;
pub mod keymap;
pub mod keys;
pub mod layouts;
pub mod ownership;
mod pass;
pub mod pointer;
pub mod pointer_gestures;
pub mod virtual_input;

pub use wm_input::{KeyRoute, Keyboard};
use wm_settings::config::Combo;

/// Pass routing, implemented in `pass`.
trait PassState {
    fn release_pass(&mut self, time: u32, key: u32, before: [u32; 4]);

    fn pass_press(&mut self, time: u32, combo: Combo, bound: bool, before: [u32; 4]) -> bool;
}
