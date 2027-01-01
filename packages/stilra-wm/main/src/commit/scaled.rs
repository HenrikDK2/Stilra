//! Lives in `wm_commit_pixels`; its tests need the whole compositor.

pub(crate) mod crop;
pub(crate) mod downscale;
pub(crate) mod gpu;
pub(crate) mod rescale;
pub(crate) mod snapshot;
pub(crate) mod texture;
#[cfg(feature = "unit-tests")]
use super::{PixelStorage, Rect};
#[cfg(feature = "unit-tests")]
use crate::commit::scaled::crop::ScaledCropSurfaceOps as _;
#[cfg(feature = "unit-tests")]
use crate::commit::scaled::gpu::ScaledGpuSurfaceOps as _;
#[cfg(feature = "unit-tests")]
use crate::commit::viewport::Swapped;
#[cfg(feature = "unit-tests")]
use crate::scale::resample::{Source, resample};
#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_model::sampling;
pub(crate) use wm_commit_pixels::scaled::ScaledStateOps;
pub(crate) use wm_commit_pixels::scaled::kept_size;
#[cfg(feature = "unit-tests")]
mod tests;
