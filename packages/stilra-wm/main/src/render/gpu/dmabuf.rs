//! Lives in `wm_gpu_frame`; tests that need the whole compositor stay here.

#[cfg(feature = "unit-tests")]
use wm_gpu_frame::dmabuf::Sampling;

pub(crate) mod pq_read;

pub(crate) mod retention;

pub(crate) mod shadow;

pub(crate) mod stale;
