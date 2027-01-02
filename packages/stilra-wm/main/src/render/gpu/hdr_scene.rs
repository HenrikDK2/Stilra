//! Lives in `wm_gpu_scene`; tests that need the whole compositor stay here.

#[cfg(feature = "unit-tests")]
use crate::render::views::frame::ViewsFrameState as _;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_gpu_scene::hdr_scene::*;
#[cfg(feature = "unit-tests")]
use wm_render::gpu_capture::CaptureStateOps as _;

#[cfg(feature = "unit-tests")]
mod tests;
