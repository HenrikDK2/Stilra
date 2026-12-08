//! `subsurface-frames` mode: a subsurface whose frame callbacks drive a commit of both
//! itself and its parent, like a browser compositing a video or content layer.
use super::Surface;
use crate::{buffers::Buffers, surface_mode::Mode};
use wayland_client::{
    QueueHandle,
    protocol::{wl_subsurface::WlSubsurface, wl_surface},
};

/// Edge length of the subsurface buffers.
const SIZE: i32 = 256;

/// The child surface and its buffers.
pub(super) struct Sub {
    pub(super) surface: wl_surface::WlSurface,
    pub(super) buffers: Buffers,
    /// Keeps the role alive.
    _role: WlSubsurface,
}

impl Sub {
    pub(super) fn new(
        surface: wl_surface::WlSurface,
        role: WlSubsurface,
        buffers: Buffers,
        desync: bool,
    ) -> Self {
        if desync {
            role.set_desync();
        }

        role.set_position(32, 32);

        Self {
            surface,
            buffers,
            _role: role,
        }
    }

    pub(super) fn size() -> (i32, i32) {
        (SIZE, SIZE)
    }
}

impl Surface {
    /// Commit the subsurface with a frame callback request. False when both of its buffers
    /// are still held by the compositor.
    pub(super) fn sub_frame(&mut self, queue: &QueueHandle<Self>) -> bool {
        let Some(sub) = self.sub.as_mut() else {
            return true;
        };

        let attached = sub
            .buffers
            .attach(&sub.surface, queue, None)
            .expect("update subsurface buffer");

        if attached.is_none() {
            return false;
        }

        sub.surface.frame(queue, ());
        sub.surface.commit();

        true
    }

    /// Print one line per frame callback of the subsurface.
    pub(super) fn sub_callback(&self) {
        if self.mode == Mode::SubsurfaceFrames {
            println!("sub-callback {}", stilra_sys::time::monotonic_ns());
        }
    }
}
