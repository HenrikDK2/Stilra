//! Lives in `wm_capture_ops::flush`; its tests need the whole compositor.
pub(crate) use wm_capture_ops::flush::*;

#[cfg(feature = "unit-tests")]
mod tests;
