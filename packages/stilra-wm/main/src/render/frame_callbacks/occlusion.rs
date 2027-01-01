//! Lives in `wm_render::frame_callbacks::occlusion`; its tests need the whole compositor.

pub(crate) use wm_render::frame_callbacks::occlusion::FrameCallbacksOcclusionState;

#[cfg(feature = "unit-tests")]
use super::Rect;
#[cfg(feature = "unit-tests")]
use crate::render::fill::FillState as _;

#[cfg(feature = "unit-tests")]
mod tests;
