//! Lives in `wm_gpu_frame`; tests that need the whole compositor stay here.

#[cfg(feature = "unit-tests")]
pub(crate) use wm_gpu_frame::scanout::*;

pub(crate) mod composed;

pub(crate) mod import;

pub(crate) mod refusal;
