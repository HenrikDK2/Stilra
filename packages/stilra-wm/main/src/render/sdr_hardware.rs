//! The SDR hardware pipeline switch lives in `wm_gpu_paint::sdr_hardware`.

#[cfg(feature = "unit-tests")]
pub(crate) use wm_gpu_paint::sdr_hardware::{Caps, Pending, applied, set_caps, take_pending};

#[cfg(feature = "unit-tests")]
mod tests;
