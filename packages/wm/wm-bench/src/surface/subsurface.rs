//! Subsurface modes. `subsurface-frames`: a subsurface whose frame callbacks drive a commit
//! of both itself and its parent, like a browser compositing a video or content layer.
//! `callback-loop`: a mapped subsurface that only re-requests frame callbacks, like an idle
//! browser content layer waiting for its next paint.
use super::Surface;
use crate::{buffers::Buffers, surface_mode::Mode};
use wayland_client::{
    QueueHandle, delegate_noop,
    globals::GlobalList,
    protocol::{
        wl_compositor::WlCompositor, wl_shm::WlShm, wl_subcompositor::WlSubcompositor,
        wl_subsurface::WlSubsurface, wl_surface,
    },
};

use wayland_protocols::wp::linux_dmabuf::zv1::client::zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1;

delegate_noop!(Surface: ignore WlSubcompositor);
delegate_noop!(Surface: ignore WlSubsurface);

/// Edge length of the subsurface buffers.
const SIZE: i32 = 256;

/// `callback-loop` prints `cycles N` after every this many callbacks.
const CALLBACK_LOOP_REPORT: u64 = 16;

/// Globals the child surface and its buffers are created from.
pub(super) struct Parts<'a> {
    pub(super) compositor: &'a WlCompositor,
    pub(super) shm: &'a WlShm,
    /// Bound when `WM_BENCH_BUFFER=udmabuf|gpu`: the child's buffers are dmabufs too.
    pub(super) dmabuf: Option<&'a ZwpLinuxDmabufV1>,
}

/// The child surface and its buffers.
pub(super) struct Sub {
    pub(super) surface: wl_surface::WlSurface,
    pub(super) buffers: Buffers,
    /// Frame callbacks received in `callback-loop` mode.
    cycles: u64,
    /// The first buffer was attached; `callback-loop` commits none after it.
    mapped: bool,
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
            cycles: 0,
            mapped: false,
            _role: role,
        }
    }

    /// Bind the subcompositor and create the child of `parent` with its buffers when `mode`
    /// has one. `callback-loop` and a `desync` second argument desynchronize it.
    pub(super) fn for_mode(
        mode: Mode,
        args: &[String],
        globals: &GlobalList,
        parts: &Parts,
        parent: &wl_surface::WlSurface,
        queue: &QueueHandle<Surface>,
    ) -> crate::Result<Option<Self>> {
        if !mode.has_subsurface() {
            return Ok(None);
        }

        let desync =
            mode == Mode::CallbackLoop || args.get(1).is_some_and(|argument| argument == "desync");
        let subcompositor = globals.bind::<WlSubcompositor, _, _>(queue, 1..=1, ())?;
        let child = parts.compositor.create_surface(queue, ());
        let role = subcompositor.get_subsurface(&child, parent, queue, ());
        let buffers = Buffers::new(parts.shm, queue, (SIZE, SIZE), true, None, parts.dmabuf)?;

        Ok(Some(Self::new(child, role, buffers, desync)))
    }
}

impl Surface {
    /// Commit the subsurface with a frame callback request. False when both of its buffers
    /// are still held by the compositor.
    pub(super) fn sub_frame(&mut self, queue: &QueueHandle<Self>) -> bool {
        let callback_only = self.mode == Mode::CallbackLoop;
        let Some(sub) = self.sub.as_mut() else {
            return true;
        };

        if !(callback_only && sub.mapped) {
            let attached = sub
                .buffers
                .attach(&sub.surface, queue, None)
                .expect("update subsurface buffer");

            if attached.is_none() {
                return false;
            }

            sub.mapped = true;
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
            Mode::CallbackLoop => {
                // Only the child asks for callbacks in this mode; no buffer, no parent commit.
                self.sub_frame(queue);

                if let Some(sub) = self.sub.as_mut() {
                    sub.cycles += 1;

                    if sub.cycles == 1 || sub.cycles.is_multiple_of(CALLBACK_LOOP_REPORT) {
                        println!("cycles {}", sub.cycles);
                    }
                }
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
