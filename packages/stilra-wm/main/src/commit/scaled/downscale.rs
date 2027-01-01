//! Lives in `wm_commit_pixels`; its tests need the whole compositor.

#[cfg(feature = "unit-tests")]
use crate::scale::surface::Placement;
#[cfg(feature = "unit-tests")]
use wm_commit_model::downscale::pays;
pub(crate) use wm_commit_pixels::scaled::downscale::ScaledDownscaleStateOps;
pub(crate) use wm_commit_pixels::scaled::downscale::ScaledDownscaleSurfaceOps;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_pixels::scaled::downscale::margin;
#[cfg(feature = "unit-tests")]
use wm_core::layout::Rect;
#[cfg(feature = "unit-tests")]
mod tests;
