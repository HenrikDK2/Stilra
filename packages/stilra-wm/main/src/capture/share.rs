//! Lives in `wm_capture_ops::share`; its tests need the whole compositor.
mod actions;
pub(crate) use actions::ShareActions;
pub(crate) mod picker;
mod streams;
pub(crate) use streams::ShareStreams;
pub(crate) mod shortcuts;

pub(crate) use wm_capture_ops::share::{Bind, ShareConfig, send_config};
