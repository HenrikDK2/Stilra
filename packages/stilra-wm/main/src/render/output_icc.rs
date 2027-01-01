//! The output's ICC profile is read by `wm_gpu_paint::output_icc`.
pub(crate) use wm_gpu_paint::output_icc::load_profile;

#[cfg(feature = "unit-tests")]
use wm_gpu_paint::output_icc::PROFILE_LOADS;

#[cfg(feature = "unit-tests")]
mod tests;
