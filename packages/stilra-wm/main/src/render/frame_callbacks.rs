//! Lives in `wm_render::frame_callbacks`; its tests need the whole compositor.

pub(crate) mod overdue;
#[cfg(feature = "testing")]
pub(crate) use wm_render::frame_callbacks::FrameCallbacksState;
