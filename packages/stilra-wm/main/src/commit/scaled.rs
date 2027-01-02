//! Lives in `wm_commit_pixels`; its tests need the whole compositor.

pub(crate) mod downscale;
pub(crate) mod gpu;
pub(crate) mod rescale;
pub(crate) mod snapshot;
pub(crate) mod texture;
#[cfg(feature = "unit-tests")]
use super::Rect;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_model::sampling;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_pixels::scaled::ScaledStateOps;
