//! Lives in `wm_commit_pixels`, tests included.

pub(crate) use wm_commit_pixels::shm::ShmStateOps;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_pixels::shm::ShmSurfaceOps;
pub(crate) use wm_commit_pixels::shm::holds;
