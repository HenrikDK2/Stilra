//! Lives in `wm_capture_ops::policy`; its tests need the whole compositor.
#[cfg(feature = "unit-tests")]
pub(crate) use wm_capture_ops::policy::*;

#[cfg(feature = "unit-tests")]
mod tests;
