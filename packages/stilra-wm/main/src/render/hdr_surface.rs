#[cfg(feature = "unit-tests")]
use wm_gpu_paint::foreground;
#[cfg(feature = "unit-tests")]
mod gpu_tests;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_scene::pixels::{sdr_description, shadow_white};
#[cfg(feature = "unit-tests")]
mod paths;
#[cfg(feature = "unit-tests")]
mod pixels;
#[cfg(feature = "unit-tests")]
use crate::state::PixelStorage;

#[cfg(feature = "unit-tests")]
use stilra_color::ColorDescription;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_pixels::hdr_import::import;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_pixels::hdr_import::sampled_with as mark_gpu_sampled;
pub(crate) use wm_commit_pixels::hdr_import::{begin, import_with};
pub(crate) use wm_hdr::gpu::invalidate_shadows;
#[cfg(feature = "unit-tests")]
use wm_hdr::gpu::reread_stale_half_floats;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_hdr::paths::plan;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_hdr::paths::plan_unified;
pub(crate) use wm_hdr::visibility::{HdrState, content_on};

#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_model::hdr_image::Image;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_model::hdr_image::Path;
pub(crate) use wm_commit_model::hdr_image::ReadWhite;
