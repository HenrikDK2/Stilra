//! Lives in `wm_commit_pixels`; its tests need the whole compositor.

#[cfg(feature = "unit-tests")]
use super::outline::{Corners, corner_probe_area};
pub(crate) use wm_commit_pixels::corner_key::CornerOutlineState;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_pixels::corner_key::detect_corners;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_pixels::corner_key::has_pixel_corners;
#[cfg(feature = "unit-tests")]
mod tests;
