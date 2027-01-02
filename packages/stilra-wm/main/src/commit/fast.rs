//! Lives in `wm_commit_pixels`; its tests need the whole compositor.

#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_pixels::fast::FastStateOps;
#[cfg(feature = "unit-tests")]
mod tests;
