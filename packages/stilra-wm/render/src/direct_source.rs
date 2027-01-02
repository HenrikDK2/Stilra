//! Pixels behind a direct-present lease: a shm pool or a CPU-mappable dma-buf.
//!
//! Direct present keeps the client buffer instead of copying it, so readers that
//! still need pixels (frame dumps, window capture, leaving direct present) read
//! them here, at their own cost, never on the commit path. GPU dma-bufs, leased only
//! while a KMS plane shows them, have no CPU view: leaving the plane imports them
//! through the Vulkan copier (`State::restore_lease`).
use crate::views::frame::ViewsFrameState as _;
use wm_buffer::shm::Buffer;
pub use wm_commit_model::direct::BufferInfo;
use wm_state::State;
use wm_trace_model::PresentPath;

use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};

/// Direct source behaviour of the compositor.
pub trait DirectSourceState {
    /// Path the backend would take for `buffer`. Dma-bufs present directly only on
    /// backends that read them without a copy on the frame path (headless, KMS planes).
    fn lease_path(&self, buffer: &WlBuffer) -> PresentPath;
}

impl DirectSourceState for State {
    fn lease_path(&self, buffer: &WlBuffer) -> PresentPath {
        if self.drawn_output().transform != stilra_scale::Transform::Normal {
            PresentPath::Compose
        } else if buffer.data::<Buffer>().is_some() {
            self.direct.shm_path
        } else if self.direct.cpu_dmabuf {
            PresentPath::Direct
        } else {
            PresentPath::Compose
        }
    }
}

#[cfg(test)]
mod tests;
