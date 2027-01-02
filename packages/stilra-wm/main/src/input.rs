//! Input handling lives in `wm-input-ops`; this module keeps the old paths.

pub use wm_input::KeyRoute;
pub(crate) use wm_input_ops::caps;
pub(crate) use wm_input_ops::input_devices;
pub(crate) use wm_input_ops::keys;
pub(crate) use wm_input_ops::ownership;
mod host;
pub(crate) mod layouts;
pub(crate) mod pointer;
pub(crate) mod virtual_input;
