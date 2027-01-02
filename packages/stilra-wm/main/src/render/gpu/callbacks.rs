//! Lives in `wm_gpu_paint::callbacks`; its tests run through the compositor fixture.

#[cfg(feature = "unit-tests")]
use crate::render::frame_callbacks::FrameCallbacksState as _;
#[cfg(feature = "unit-tests")]
use wm_gpu_paint::callbacks::send_completed;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_gpu_paint::callbacks::{GpuCallbacksCrateState, GpuCallbacksState};
#[cfg(feature = "unit-tests")]
pub(super) use wm_gpu_paint::callbacks::{complete, retire, submit};

#[cfg(feature = "unit-tests")]
mod retirement_tests;

#[cfg(feature = "unit-tests")]
mod eligibility_tests;

#[cfg(feature = "unit-tests")]
mod prefix_tests;

#[cfg(feature = "unit-tests")]
pub(crate) mod test_client;

#[cfg(feature = "unit-tests")]
mod cursor_tests;
