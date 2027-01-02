//! Lives in `wm_commit_dmabuf`; its tests need the whole compositor.

#[cfg(feature = "unit-tests")]
use wm_commit_dmabuf::held::{Snapshot, SurfaceHolds};
#[cfg(feature = "unit-tests")]
use {
    wayland_server::{backend::ObjectId, protocol::wl_buffer::WlBuffer},
    wm_commit_model::release::Held,
};

#[cfg(feature = "unit-tests")]
mod tests;
