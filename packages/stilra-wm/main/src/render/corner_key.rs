//! Lives in `wm_commit_pixels`; its tests need the whole compositor.

#[cfg(feature = "unit-tests")]
use super::{
    Rect,
    outline::{Corners, corner_probe_area},
};
#[cfg(feature = "unit-tests")]
use crate::{output::scale::surface::Placement, scale::resample::Source};
#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_pixels::corner_key::CornerOutlineState;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_pixels::corner_key::detect_corners;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_pixels::corner_key::has_pixel_corners;
#[cfg(feature = "unit-tests")]
mod tests;
#[cfg(feature = "unit-tests")]
use wm_commit_pixels::corner_key::buffer_region;
#[cfg(feature = "unit-tests")]
use wm_commit_pixels::corner_key::hash::Probe;
#[cfg(feature = "unit-tests")]
use wm_commit_pixels::corner_key::hash::hash_block;
