//! Lives in `wm_gpu_frame`; tests that need the whole compositor stay here.

#[cfg(feature = "unit-tests")]
use super::Device;
#[cfg(feature = "unit-tests")]
use super::Scanout;
#[cfg(feature = "unit-tests")]
use super::request;
#[cfg(feature = "unit-tests")]
use super::request::Assignment;
#[cfg(feature = "unit-tests")]
use super::request::Prop;
#[cfg(feature = "unit-tests")]
use super::request::Shown;
#[cfg(feature = "unit-tests")]
use crate::render::planes::Format;
#[cfg(feature = "unit-tests")]
use crate::render::planes::PlaneModel;
#[cfg(feature = "unit-tests")]
use crate::render::planes::Slot;
#[cfg(feature = "unit-tests")]
use crate::render::views::frame::ViewsFrameState as _;
#[cfg(feature = "unit-tests")]
use crate::state::State;
#[cfg(feature = "unit-tests")]
use wm_core::layout::Rect;
#[cfg(feature = "unit-tests")]
use wm_kms::gpu_target;
#[cfg(feature = "unit-tests")]
use wm_kms::gpu_target::GpuTargets;

#[cfg(feature = "unit-tests")]
pub(crate) mod tests;
