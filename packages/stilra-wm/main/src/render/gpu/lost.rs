//! Lives in `wm_gpu_frame`; tests that need the whole compositor stay here.

pub(crate) use wm_gpu_frame::lost::*;

#[cfg(feature = "unit-tests")]
mod tests;
