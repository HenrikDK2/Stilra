//! Toplevel capture source: one window's surface tree, live while covered or hidden.

pub mod direct;
pub mod hidden;
pub mod intake;
pub(crate) use wm_capture_window::{
    tree::{self, buffer_bounds, find},
    window::ComposeWindow,
};

pub use direct::DirectWindowCapture;
pub use hidden::HiddenWindowCapture;
pub use intake::WindowIntake;

pub(crate) use wm_capture_model::window::Window;
