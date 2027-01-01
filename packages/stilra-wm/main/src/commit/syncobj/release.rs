//! Lives in `wm_commit_dmabuf`; its tests need the whole compositor.

pub(crate) use wm_commit_dmabuf::syncobj_release::SyncobjReleaseStateOps;
#[cfg(feature = "unit-tests")]
use {
    super::Point,
    crate::state::State,
    std::sync::Arc,
    stilra_sys_display::drm::syncobj::Timeline,
    wayland_server::{Resource, protocol::wl_buffer::WlBuffer},
    wm_buffer::dmabuf::Image,
    wm_commit_model::syncobj::{MAX_RELEASE_POINTS_PER_CLIENT, MAX_TIMELINES_PER_CLIENT},
};

#[cfg(feature = "unit-tests")]
pub(super) mod bounds_tests;

#[cfg(feature = "unit-tests")]
mod tests;
