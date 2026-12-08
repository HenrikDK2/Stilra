//! `subsurface-frames` mode: a subsurface whose frame callbacks drive a commit of both
//! itself and its parent, like a browser compositing a video or content layer.
use super::Surface;
use crate::{buffers::Buffers, surface_mode::Mode};
use wayland_client::{
    QueueHandle,
    globals::GlobalList,
    protocol::{
        wl_compositor::WlCompositor, wl_shm::WlShm, wl_subcompositor::WlSubcompositor,
        wl_subsurface::WlSubsurface, wl_surface,
    },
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

    /// Bind the subcompositor and create the child of `parent` with its buffers.
    pub(super) fn create(
        globals: &GlobalList,
        compositor: &WlCompositor,
        shm: &WlShm,
        parent: &wl_surface::WlSurface,
        queue: &QueueHandle<Surface>,
        desync: bool,
    ) -> crate::Result<Self> {
        let subcompositor = globals.bind::<WlSubcompositor, _, _>(queue, 1..=1, ())?;
        let child = compositor.create_surface(queue, ());
        let role = subcompositor.get_subsurface(&child, parent, queue, ());
        let buffers = Buffers::new(shm, queue, (SIZE, SIZE), true, None, None)?;

        Ok(Self::new(child, role, buffers, desync))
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

    /// Frame callbacks of the subsurface and activate modes; true when handled.
    pub(super) fn extra_mode_callback(&mut self, queue: &QueueHandle<Self>) -> bool {
        match self.mode {
            Mode::SubsurfaceFrames => {
                println!("sub-callback {}", stilra_sys::time::monotonic_ns());
                self.frame(queue);
            }
            Mode::ActivateFrames => {
                // The redraw's frame callback: the compositor composed and presented it.
                if self.activation.callbacks > 0 {
                    self.activation.callbacks -= 1;
                    println!("redraw");
                }
            }
            _ => return false,
        }

        true
    }
}
