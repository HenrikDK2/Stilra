//! Lives in `wm_commit_pixels`; its tests need the whole compositor.

pub(crate) mod recovery;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_pixels::dmabuf::lease::DmabufLeaseStateOps;
