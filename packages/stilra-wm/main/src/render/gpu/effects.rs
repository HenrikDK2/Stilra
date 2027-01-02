//! Lives in `wm_gpu_scene`; tests that need the whole compositor stay here.

#[cfg(feature = "unit-tests")]
use super::scene;
#[cfg(feature = "unit-tests")]
use super::scene::area;
#[cfg(feature = "unit-tests")]
use crate::state::State;
#[cfg(feature = "unit-tests")]
use caches::{Entry, Key};
#[cfg(feature = "unit-tests")]
use caches::{LiveCaches as _, SurfaceKey as _};
#[cfg(feature = "unit-tests")]
use stilra_sys_vulkan::vk::Uploads;
#[cfg(feature = "unit-tests")]
use wm_core::layout::Rect;
#[cfg(feature = "unit-tests")]
use wm_gpu_model::blur::BACKDROP_LIMIT;
#[cfg(feature = "unit-tests")]
use wm_gpu_scene::effects::caches;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_gpu_scene::effects::*;

#[cfg(feature = "unit-tests")]
mod fast_path_tests;

#[cfg(feature = "unit-tests")]
mod tests;

#[cfg(feature = "unit-tests")]
pub(super) mod propagation_test_support;
