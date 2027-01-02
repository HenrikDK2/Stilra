//! Lives in `wm_capture_ops::share`; its tests need the whole compositor.
mod actions;
#[cfg(feature = "unit-tests")]
pub(crate) use actions::ShareActions;
pub(crate) mod picker;
mod streams;
#[cfg(feature = "unit-tests")]
pub(crate) use streams::ShareStreams;
pub(crate) mod shortcuts;

#[cfg(feature = "unit-tests")]
pub(crate) use wm_capture_ops::share::Bind;
pub(crate) use wm_capture_ops::share::ShareConfig;
