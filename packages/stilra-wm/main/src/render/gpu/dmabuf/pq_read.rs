//! Lives in `wm_gpu_frame`; tests that need the whole compositor stay here.

#[cfg(feature = "unit-tests")]
pub(crate) use wm_gpu_frame::dmabuf::pq_read::*;

#[cfg(feature = "unit-tests")]
mod tests;
