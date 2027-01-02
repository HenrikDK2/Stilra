//! Lives in `wm_commit_pixels`; its tests need the whole compositor.

#[cfg(feature = "testing")]
pub(crate) use wm_commit_pixels::dmabuf::lease::DmabufLeaseStateOps;
