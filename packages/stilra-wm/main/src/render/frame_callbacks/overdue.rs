//! Lives in `wm_render::frame_callbacks::overdue`; its tests need the whole compositor.

pub(crate) use wm_render::frame_callbacks::overdue::{FrameCallbacksOverdueState, TOKEN};

#[cfg(feature = "unit-tests")]
mod tests;
