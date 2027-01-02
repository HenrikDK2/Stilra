//! Capture readback glue: the root's capture state and frame copy feed
//! `wm_gpu::capture`.
use crate::capture_hdr::HdrCapture as _;
use crate::views::{ViewsState as _, frame::ViewsFrameState as _};
use std::io::Result;
use stilra_sys::event::Poll;
use stilra_sys_vulkan_canvas::CapturePlanes;
use wm_core_api::pixels::Pixels;
pub use wm_gpu::capture::CAPTURE;
use wm_gpu::capture::CaptureTargets;
use wm_state::GpuRenderer as Renderer;
use wm_state::State;

/// Capture follows scene damage. Scanout image repair and erasing the
/// display-only ring are independent of changes to the captured pixels.
pub fn record(readback: &mut wm_gpu::capture::Readback, state: &mut State) {
    let reads = state.capture.reads_frame();
    let composed = state.capture.needs_composition();

    if composed {
        state.capture.record(&state.dirty);
    }

    readback.record(
        reads.then(|| state.dirty.iter()),
        state.drawn_area(),
        composed,
        (reads || composed).then_some(state.capture.epoch),
    );
}

/// `State` operations of this module.
pub trait CaptureStateOps {
    fn gpu_capture_planes(&self) -> CapturePlanes;

    fn has_fresh_gpu_capture(&self) -> bool;

    fn gpu_captured_hdr(&self) -> bool;

    /// Vulkan composed the latest frame, not the CPU path beside it.
    fn gpu_composed(&self) -> bool;

    /// When the render fence of the last KMS frame signalled, once; for pacing.
    /// Called when the flip lands: a fence nobody watches is read here.
    fn gpu_signalled(
        &mut self,
        poll: &Poll,
        lost: impl FnOnce(&mut Self, Renderer, std::io::Error, &Poll),
    ) -> Option<u64>;

    /// When the client fences the last GPU frame waited on signalled, if any.
    fn gpu_client_wait(&self) -> Option<u64>;

    /// A render fence the loop waited for signalled: that of the monitors whose frame it is.
    fn gpu_capture_wake(
        &mut self,
        poll: &Poll,
        lost: impl Fn(&mut Self, Renderer, std::io::Error, &Poll) + Copy,
    );

    /// Whether the frame of another monitor still runs on the GPU, which takes one at a
    /// time. The loop then wakes when it is done.
    fn gpu_taken(&mut self, poll: &Poll) -> bool;

    fn finish_gpu_capture(&mut self) -> Result<()>;
}

impl CaptureStateOps for State {
    fn gpu_capture_planes(&self) -> CapturePlanes {
        if !self.capture.reads_frame() {
            CapturePlanes::Disabled
        } else if self.has_pq_pixels() {
            CapturePlanes::SceneAndPq
        } else {
            CapturePlanes::Scene
        }
    }

    fn has_fresh_gpu_capture(&self) -> bool {
        self.capture.active()
            && self.render.gpu.as_ref().is_some_and(|gpu| {
                let epoch = self.capture.epoch;
                self.views
                    .any_fresh_gpu_capture(gpu.capture_fresh(epoch), epoch)
            })
    }

    #[inline]
    fn gpu_captured_hdr(&self) -> bool {
        self.gpu_composed() && self.render.output_color.is_some()
    }

    #[inline]
    fn gpu_composed(&self) -> bool {
        self.render.gpu.as_ref().is_some_and(|gpu| !gpu.core.direct)
    }

    fn gpu_signalled(
        &mut self,
        poll: &Poll,
        lost: impl FnOnce(&mut Self, Renderer, std::io::Error, &Poll),
    ) -> Option<u64> {
        let sequence = self.clock.seq;

        match self.render.gpu.as_mut()?.core.signalled(poll, sequence) {
            Ok(signalled) => signalled,
            Err(error) => {
                let gpu = self.render.gpu.take()?;
                lost(self, gpu, error, poll);
                None
            }
        }
    }

    #[inline]
    fn gpu_client_wait(&self) -> Option<u64> {
        self.render.gpu.as_ref()?.core.capture.client_wait_ns
    }

    fn gpu_capture_wake(
        &mut self,
        poll: &Poll,
        lost: impl Fn(&mut Self, Renderer, std::io::Error, &Poll) + Copy,
    ) {
        if !self.views.several() {
            return self.finish_watched_frame(poll, lost);
        }

        for output in self.views.outputs() {
            self.in_view(output, |state| {
                let gpu = state.render.gpu.as_ref();

                if state.views.entered_has_gpu() && gpu.is_some_and(|gpu| gpu.core.capture.woke()) {
                    state.finish_watched_frame(poll, lost);
                }
            });
        }
    }

    fn gpu_taken(&mut self, poll: &Poll) -> bool {
        if !self.views.several() {
            return false;
        }

        let taken = self.views.outputs().into_iter().any(|output| {
            self.in_view(output, |state| {
                if !state.views.entered_has_gpu() {
                    return false;
                }

                let capture = state.render.gpu.as_mut().map(|gpu| &mut gpu.core.capture);
                capture.is_some_and(|held| held.running() && held.watch_held(poll).is_ok())
            })
        });

        // The device can be a moment behind the fence it signalled.
        if !taken
            && let Some(gpu) = &self.render.gpu
            && let Err(error) = gpu.core.canvas.completed()
        {
            stilra_log::debug!("renderer", "gpu: wait for the capture fence: {error}");
        }

        taken
    }

    fn finish_gpu_capture(&mut self) -> Result<()> {
        let drawn = self.drawn_area();
        let Some(gpu) = &mut self.render.gpu else {
            return Ok(());
        };

        let stream = self
            .render
            .output_color
            .as_mut()
            .filter(|_| self.capture.reads_pq_stream())
            .and_then(|output| match &mut output.pixels {
                Pixels::Memory(words) => Some(words),
                _ => None,
            });

        gpu.core.finish_capture(CaptureTargets {
            reads_frame: self.capture.reads_frame(),
            size: (self.w, self.h),
            drawn: (drawn.w, drawn.h),
            frame: &mut self.frame,
            hdr_bytes: &mut self.capture.hdr_bytes,
            stream,
        })
    }
}

trait CaptureStateLocal {
    fn finish_watched_frame(
        &mut self,
        poll: &Poll,
        lost: impl Fn(&mut Self, Renderer, std::io::Error, &Poll) + Copy,
    );
}

impl CaptureStateLocal for State {
    fn finish_watched_frame(
        &mut self,
        poll: &Poll,
        lost: impl Fn(&mut Self, Renderer, std::io::Error, &Poll) + Copy,
    ) {
        let sequence = self.clock.seq;

        if let Some(gpu) = &mut self.render.gpu
            && let Err(error) = gpu.core.capture_signalled(sequence, poll)
            && let Some(gpu) = self.render.gpu.take()
        {
            lost(self, gpu, error, poll);
            return;
        }

        if self
            .render
            .gpu
            .as_ref()
            .is_some_and(|gpu| gpu.core.capture.holds_fence())
            && let Err(error) = self.finish_gpu_capture()
            && let Some(gpu) = self.render.gpu.take()
        {
            lost(self, gpu, error, poll);
        }
    }
}
