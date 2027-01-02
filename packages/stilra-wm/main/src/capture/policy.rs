//! Lives in `wm_capture_ops::policy`; its tests need the whole compositor.
pub(crate) use wm_capture_ops::policy::*;

#[cfg(feature = "unit-tests")]
mod tests;
