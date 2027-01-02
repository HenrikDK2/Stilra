//! Lives in `wm_commit_dmabuf`; its tests need the whole compositor.

#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_dmabuf::scanout::DmabufScanoutStateOps;
#[cfg(feature = "unit-tests")]
use wm_commit_dmabuf::scanout::MAX_FEEDBACK_PER_CLIENT;
#[cfg(feature = "unit-tests")]
use {
    crate::render::planes::Planner,
    wayland_protocols::wp::linux_dmabuf::zv1::server::zwp_linux_dmabuf_feedback_v1 as feedback,
    wm_commit_model::feedback::{Feedback, Tranche},
};

#[cfg(feature = "unit-tests")]
mod tests;
