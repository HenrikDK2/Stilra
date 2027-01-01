//! Lives in `wm_capture_ops::window::hidden`; its tests need the whole compositor.
#[cfg(feature = "unit-tests")]
pub(crate) use wm_capture_ops::window::hidden::*;

#[cfg(feature = "unit-tests")]
mod tests;
