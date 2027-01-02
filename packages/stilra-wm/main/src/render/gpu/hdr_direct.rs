//! Lives in `wm_gpu_frame`; tests that need the whole compositor stay here.

#[cfg(feature = "unit-tests")]
use stilra_sys_vulkan::shaders::Color;
#[cfg(feature = "unit-tests")]
use wm_core::layout::Rect;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_gpu_frame::hdr_direct::*;

#[cfg(feature = "unit-tests")]
mod blending_tests;

#[cfg(feature = "unit-tests")]
mod tests;
