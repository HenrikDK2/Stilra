//! Dumb-buffer frames (`wm_gpu::dumb`): the root composes the mirrored frame and
//! presents emulated buffers in tests.
use super::{cursor, lost};
use crate::render::gpu::GpuFramePlan;
use crate::render::gpu::GpuModState as _;
use crate::render::gpu::compose::GpuCompose;
use crate::render::gpu::dmabuf::ImportsSample as _;
use crate::render::gpu::lost::GpuLostPeerState;
use crate::render::gpu::offscreen::GpuOffscreenRenderer;
use crate::render::gpu::targets::GpuTargetState;
use crate::{render::views::frame::ViewsFrameState as _, state::State};
use std::io::Result;
use wm_core::layout::Rect;
use wm_state::GpuRenderer as Renderer;

/// Gpu dumb behaviour of the compositor.
pub(crate) trait GpuDumbState {
    /// Composes this frame on Vulkan with its displayed image mirrored, and waits for
    /// it: a dumb buffer takes no fence. `cursor` draws the pointer in the frame (a
    /// sprite the plane cannot take). Returns the damage the frame read back. A lost
    /// renderer is rebuilt on lavapipe (`State::gpu_fallback`) and the frame composed
    /// there; `None` only without a renderer (the CPU path draws then).
    fn gpu_compose_dumb(&mut self, cursor: bool) -> Option<Vec<Rect>>;
}

impl GpuDumbState for State {
    #[inline]
    fn gpu_compose_dumb(&mut self, cursor: bool) -> Option<Vec<Rect>> {
        self.gpu_compose_dumb_inner(cursor, true)
    }
}

/// Gpu dumb behaviour of the compositor.
trait GpuDumbOwnState {
    fn gpu_compose_dumb_inner(&mut self, cursor: bool, retry: bool) -> Option<Vec<Rect>>;
}

impl GpuDumbOwnState for State {
    fn gpu_compose_dumb_inner(&mut self, cursor: bool, retry: bool) -> Option<Vec<Rect>> {
        let mut gpu = self.render.gpu.take()?;
        gpu.imports.begin_compose(&mut self.trace);

        if gpu.imports.lost {
            self.gpu_lost(gpu, lost::import_error(), &self.sync.poll.clone());
            return retry
                .then(|| self.gpu_compose_dumb_inner(cursor, false))
                .flatten();
        }

        if gpu.core.direct {
            self.dirty.add(self.drawn_area());
            gpu.core.direct = false;
        }

        self.retire_gpu_targets_for_dumb();
        cursor::sync(&mut gpu.cursor, self, cursor);
        super::display::damage(self);
        gpu.prepare_frame(self);
        let frame = gpu
            .fit(self)
            .and_then(|()| {
                gpu.request_mirror(self);
                gpu.draw(self)
            })
            .and_then(|(fence, _)| {
                gpu.core.canvas.completed()?;
                gpu.core.hold(fence, &self.sync.poll)
            });

        if let Err(cause) = frame {
            self.gpu_lost(gpu, cause, &self.sync.poll.clone());
            return retry
                .then(|| self.gpu_compose_dumb_inner(cursor, false))
                .flatten();
        }

        self.dirty.clear();
        let damage = std::mem::take(&mut gpu.core.mirror.damage);
        self.render.gpu = Some(gpu);

        Some(damage)
    }
}

/// Gpu dumb behaviour of the renderer.
pub(super) trait GpuDumbRenderer {
    /// The next frame reads its damage back into the mirror.
    fn request_mirror(&mut self, state: &State);
}

impl GpuDumbRenderer for Renderer {
    fn request_mirror(&mut self, state: &State) {
        self.core.request_mirror(
            state.render.output_color.is_some(),
            state.drawn_area().w as usize,
        );
    }
}

/// Gpu dumb behaviour of the compositor.
pub(super) trait GpuDumbPeerState {
    /// An emulated dumb buffer has the same synchronous presentation boundary as KMS.
    fn finish_emulated_frame(&mut self, poll: &stilra_sys::event::Poll) -> Result<()>;
    /// After a mirrored headless frame's fence, copies it into the emulated buffers.
    fn present_emulated(&mut self) -> Result<()>;
}

impl GpuDumbPeerState for State {
    fn finish_emulated_frame(&mut self, poll: &stilra_sys::event::Poll) -> Result<()> {
        if emulating()
            && let Some(gpu) = &self.render.gpu
            && gpu.core.pending.is_some()
        {
            gpu.core.canvas.completed()?;
            let refresh = (self.drawn_output().refresh_mhz / 1000).max(1) as u32;
            self.gpu_complete(poll, refresh)?;
        }
        Ok(())
    }

    fn present_emulated(&mut self) -> Result<()> {
        #[cfg(feature = "testing")]
        if let Some(gpu) = self.render.gpu.as_mut()
            && emulating()
        {
            let damage = std::mem::take(&mut gpu.core.mirror.damage);

            if !damage.is_empty() {
                let gpu = &*gpu;
                super::emulated::BUFFERS.with_borrow_mut(|buffers| match buffers {
                    Some(buffers) => buffers.present(gpu, &damage),
                    None => Ok(()),
                })?;
            }
        }

        Ok(())
    }
}

/// Headless frames present through emulated dumb buffers (testing only).
pub(super) fn emulating() -> bool {
    #[cfg(feature = "testing")]
    return super::emulated::active();

    #[cfg(not(feature = "testing"))]
    false
}
