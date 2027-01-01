//! Client dma-bufs become KMS framebuffers in `wm_gpu_paint::import`.
pub(crate) use wm_gpu_paint::import::{acquire_fence, fb_source};

#[cfg(feature = "unit-tests")]
use super::FbSource;
#[cfg(feature = "unit-tests")]
use super::request::Assignment;
#[cfg(feature = "unit-tests")]
use super::request::Prop;
#[cfg(feature = "unit-tests")]
use crate::commit::syncobj::ShownAcquire;
#[cfg(feature = "unit-tests")]
use wm_scanout_model::imports::Imports;
#[cfg(feature = "unit-tests")]
use wm_scanout_model::imports::MAX_IMPORTS;

#[cfg(feature = "unit-tests")]
mod tests;
