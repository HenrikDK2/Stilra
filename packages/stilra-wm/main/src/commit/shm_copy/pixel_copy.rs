//! Lives in `wm_commit_pixels`; its tests need the whole compositor.

#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_pixels::shm_copy::pixel_copy::ShmCopyPixelCopyStateOps;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_pixels::shm_copy::pixel_copy::needs_full_copy;
