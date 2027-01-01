//! Lives in `wm_commit_pixels`; its tests need the whole compositor.

pub(crate) use wm_commit_pixels::fast::FastStateOps;
#[cfg(feature = "unit-tests")]
mod digest_tests;
#[cfg(feature = "unit-tests")]
mod tests;
