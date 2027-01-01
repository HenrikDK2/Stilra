//! KMS session glue: builds the plane request each frame and merges it into the commit.
use crate::render::gpu::kms::GpuKmsState;
use crate::render::gpu::targets::GpuTargetState;
use crate::render::views::frame::ViewsFrameState as _;
#[cfg(feature = "unit-tests")]
mod tests;

use crate::backend::kms::Head;
use crate::backend::kms::plan::Result;
use crate::scanout::CardDevice;
use crate::scanout::fake_cursor::kms_cursor_rect;
use crate::scanout::request::{Assignment, CursorImage};
use crate::state::State;

use stilra_sys_display::drm;

/// Adds the plane request to `out`, after the primary framebuffer was set, so a client
/// framebuffer replaces the composed one. Skipped on modeset frames, which commit the
/// initial request and composed buffer directly.
pub(in crate::backend::kms) fn apply(
    device: Option<&CardDevice>,
    state: &State,
    modeset: bool,
    out: &mut drm::AtomicRequest,
) -> Result<()> {
    apply_with(state, modeset, |request| {
        if let Some(device) = device {
            device.apply(request, out)?;
        }
        Ok(())
    })
}

fn apply_with(
    state: &State,
    modeset: bool,
    apply: impl FnOnce(&[Assignment]) -> Result<()>,
) -> Result<()> {
    if modeset {
        return Ok(());
    }

    if let Some(scanout) = &state.direct.scanout {
        apply(scanout.request())?;
    }

    Ok(())
}

fn reset_for_modeset(state: &mut State, scanned_out: &mut bool) {
    if let Some(scanout) = &mut state.direct.scanout {
        scanout.clear_request();
    }
    if let Some(planner) = &mut state.direct.planes {
        planner.clear_all_surface_rejections();
    }
    *scanned_out = false;
}

/// What the last committed frame put on the primary plane.
#[derive(Default)]
pub(in crate::backend::kms) struct Shown {
    /// A client buffer.
    pub client: bool,
    /// A GPU frame: not software, not a client buffer.
    pub gpu: bool,
    /// Consecutive GPU page flips that landed; two free the dumb buffers.
    pub gpu_flips: super::dumb_idle::GpuStreak,
}

impl Head<'_> {
    /// Plans this frame's planes. While a client buffer is on the primary plane nothing
    /// is composed; the first composed frame after it repaints the whole output.
    pub(in crate::backend::kms) fn scan_out(
        &mut self,
        state: &mut State,
        software_cursor: bool,
    ) -> Result<bool> {
        // A plane-only request cannot be validated on an inactive CRTC.
        // Use the initial modeset request and its composed buffer first, and
        // drop any previous frame's plane request and closed fence references.
        if self.modeset {
            reset_for_modeset(state, &mut self.shown.client);
            return Ok(false);
        }

        let Some(scanout) = &state.direct.scanout else {
            return Ok(false);
        };

        if self.scanout_device.is_none() {
            let device = CardDevice::new(&self.plan.card, &scanout.planes)?;
            self.scanout_device = Some(device);
        }

        let device = self.scanout_device.as_mut().expect("device created above");
        // A frame that draws the pointer itself (HDR, oversized sprite) must not also
        // plan the plane: its buffer still holds the last plane image, the white arrow.
        let shown = !software_cursor && !self.pointer.away;
        let plane = self.pointer.plane.as_ref().filter(|_| shown);
        let cursor = plane.map(|plane| CursorImage {
            fb: plane.images.fb(),
            rect: kms_cursor_rect(
                state,
                (plane.images.size().0 as i32, plane.images.size().1 as i32),
            ),
        });

        let (client, gpu) =
            state.kms_compose(device, cursor, software_cursor, self.clips.scratch());

        if client {
            // Record direct-scanout damage clips before clearing dirty.
            self.clips.record(
                super::super::damage_clips::ClipSource::Direct,
                state.dirty.iter().map(|rect| state.on_monitor(rect)),
            );
            // The composed buffers are hidden; leaving scanout repaints them in full.
            state.dirty.clear();

            for buffer in &mut self.buffers {
                buffer.damage.clear();
            }
        } else if gpu {
            self.clips
                .commit_scratch(super::super::damage_clips::ClipSource::Gpu);
        } else if self.shown.client {
            state.dirty.add(state.drawn_area());

            for buffer in &mut self.buffers {
                buffer.damage.fill();
            }
        }

        self.shown.client = client;

        Ok(gpu)
    }

    /// DRM accepted nothing. Drop only the rejected request's duplicate
    /// fences. Leave feedback, buffer releases and the back buffer unsubmitted.
    pub(in crate::backend::kms) fn retry_repaint(&mut self, state: &mut State) -> Result<()> {
        if let Some(gpu) = &mut state.render.gpu {
            gpu.core.capture.watch_held(self.poll)?;
        }

        state.cancel_gpu_frame();
        if let Some(scanout) = &mut state.direct.scanout {
            scanout.request.clear();
            scanout.fences.clear();
        }

        state.dirty.add(state.drawn_area());
        let deadline = stilra_sys::time::monotonic_ns() + state.drawn_output().refresh_period_ns();
        self.pace.timer.set_at(deadline)?;
        self.pace.deadline = Some(deadline);
        Ok(())
    }

    /// A page flip completed: framebuffers the old frame showed may be freed.
    pub(in crate::backend::kms) fn scanout_flipped(&mut self, state: &mut State) {
        if let (Some(scanout), Some(device)) = (&mut state.direct.scanout, &mut self.scanout_device)
        {
            scanout.flipped(device);
        }

        self.release_idle_dumb();
    }

    /// After two consecutive GPU flips neither dumb buffer is on screen or queued (the
    /// flip that just landed and the one it replaced both showed GPU targets), so their
    /// memory goes. A dumb frame, modeset or lost GPU target allocates them again.
    fn release_idle_dumb(&mut self) {
        let idle = self.shown.gpu && !self.shown.client && !self.modeset && self.pending.is_none();

        if self.shown.gpu_flips.landed(idle) {
            for buffer in &mut self.buffers {
                buffer.release();
            }
        }
    }
}
