//! The SDR hardware pipeline switch lives in `wm_gpu_paint::sdr_hardware`.
pub(crate) use wm_gpu_paint::sdr_hardware::{
    applied, defer, rollback, simulate, simulated_size, take_pending,
};

pub(crate) use wm_gpu_paint::sdr_hardware::{Caps, Pending, set_caps};

#[cfg(feature = "unit-tests")]
mod tests;
