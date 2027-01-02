//! Input handling lives in `wm-input-ops`; this module keeps the old paths.

#[cfg(feature = "unit-tests")]
pub(crate) use wm_input::cursor_theme;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_input::keymap::sealed_us_keymap;
pub use wm_input::{KeyRoute, Keyboard};
pub(crate) use wm_input_ops::{caps, commands, input_devices, keymap, keys, ownership};
#[cfg(feature = "unit-tests")]
pub(crate) use wm_input_ops::{focus, key_delivery, pointer_gestures};
pub(crate) mod layouts;
pub(crate) mod pointer;
pub(crate) mod virtual_input;
