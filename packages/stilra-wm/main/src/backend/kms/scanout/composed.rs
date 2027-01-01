//! The composed frame on the primary plane: a GPU target image waiting on its render
//! fence, or the backend's dumb buffer when the GPU renderer is off, lost or refused.
use super::{CursorImage, Device};
use crate::backend::kms::scanout::KmsScanoutState;
use crate::render::views::frame::ViewsFrameState as _;

use crate::{
    backend::kms::gpu_target::{
        GpuTargets, {self},
    },
    render::planes::Slot,
    state::State,
};

use std::os::fd::BorrowedFd;
use stilra_sys_vulkan::vk::Canvas;
use wm_core::layout::Rect;
use wm_profile_report::gauges::scanout;

mod adapt;
#[cfg(feature = "unit-tests")]
use super::Scanout;
#[cfg(feature = "unit-tests")]
use super::request::Assignment;
#[cfg(feature = "unit-tests")]
use super::request::Prop;
#[cfg(feature = "unit-tests")]
use super::request::Shown;
#[cfg(feature = "unit-tests")]
use super::request::{self};
#[cfg(feature = "unit-tests")]
use crate::render::planes::Format;
#[cfg(feature = "unit-tests")]
use crate::render::planes::PlaneModel;
use adapt::ComposedGrow;
pub(crate) use wm_scanout_model::composed::Composed;
pub(crate) mod fake;

#[cfg(feature = "unit-tests")]
pub(super) mod tests;

/// Scanout composed behaviour of the compositor.
pub(crate) trait ScanoutComposedState {
    fn has_gpu_target(&self) -> bool;
    fn owns_gpu_chain(&self) -> bool;
    /// Dumb composition replaces the Vulkan scanout chain with a private target.
    /// Keep imported framebuffers until the replacement flip and retain any refusal
    /// for the current renderer.
    fn retire_gpu_targets_for_dumb(&mut self);
    fn cancel_gpu_frame(&mut self);
    /// The renderer or the size of its images changed.
    fn drop_gpu_targets(&mut self);
    /// Picks the target image for a Vulkan frame, then builds its plane request.
    /// Returns whether a client buffer took the primary plane.
    fn gpu_scan_out(
        &mut self,
        device: &mut (impl Device + ?Sized),
        canvas: &mut Canvas,
        cursor: Option<CursorImage>,
    ) -> bool;
    /// Test audit: the image this frame rendered and each image's stale damage.
    fn gpu_audit_view(&self) -> Option<(usize, Vec<Vec<wm_core::layout::Rect>>)>;
    /// Run after scene damage is complete and before coalescing for paint.
    fn gpu_repair_damage(&mut self);
    /// Marks the selected image current and makes the scanout request wait on `fence`.
    fn gpu_scanned_out(&mut self, fence: BorrowedFd<'_>, client: bool);
}

impl ScanoutComposedState for State {
    fn has_gpu_target(&self) -> bool {
        self.direct
            .scanout
            .as_ref()
            .is_some_and(|s| s.gpu.frame.is_some())
    }

    fn owns_gpu_chain(&self) -> bool {
        self.direct
            .scanout
            .as_ref()
            .is_some_and(|scanout| scanout.gpu.targets.is_some())
    }

    fn retire_gpu_targets_for_dumb(&mut self) {
        if let Some(scanout) = &mut self.direct.scanout {
            scanout.gpu.drop_targets();
        }
    }

    fn cancel_gpu_frame(&mut self) {
        if let Some(scanout) = &mut self.direct.scanout
            && let Some(index) = scanout.gpu.frame.take()
            && let Some(targets) = &mut scanout.gpu.targets
        {
            targets.unused(index);
        }
    }

    fn drop_gpu_targets(&mut self) {
        if let Some(scanout) = &mut self.direct.scanout {
            scanout.gpu.lose_targets();
        }
    }

    fn gpu_scan_out(
        &mut self,
        device: &mut (impl Device + ?Sized),
        canvas: &mut Canvas,
        cursor: Option<CursorImage>,
    ) -> bool {
        let Some(scanout) = &mut self.direct.scanout else {
            return false;
        };

        if scanout
            .plane(Slot::Primary)
            .is_some_and(|plane| plane.fence)
        {
            scanout.gpu.ensure(
                device,
                canvas,
                &mut self.trace,
                self.render.output_color.is_some(),
            );
        }

        let hdr = self.render.output_color.is_some();
        let adaptive = gpu_target::initial() == gpu_target::STEADY;
        let mut acquired = scanout
            .gpu
            .acquire(adaptive, |keep| canvas.shrink_scanout(keep));

        if acquired.is_none() && scanout.gpu.targets.is_some() {
            scanout::no_free_image();
            scanout.gpu.grow(device, canvas, hdr);
            acquired = scanout.gpu.targets.as_mut().and_then(GpuTargets::acquire);
        }

        if let Some(targets) = &scanout.gpu.targets {
            scanout::images(targets.count());
        }

        if let Some(index) = acquired {
            canvas.select(index);

            scanout.gpu.frame = Some(index);
        }

        self.scan_out(device, cursor).is_some()
    }

    fn gpu_audit_view(&self) -> Option<(usize, Vec<Vec<wm_core::layout::Rect>>)> {
        let scanout = self.direct.scanout.as_ref()?;
        let targets = scanout.gpu.targets.as_ref()?;
        let frame = scanout.gpu.frame?;
        let behind = (0..targets.count()).map(|i| targets.stale(i).collect());

        Some((frame, behind.collect()))
    }

    fn gpu_repair_damage(&mut self) {
        let Rect { x, y, .. } = self.drawn_area();
        let Some(scanout) = &mut self.direct.scanout else {
            return;
        };

        if let (Some(index), Some(targets)) = (scanout.gpu.frame, &mut scanout.gpu.targets) {
            let shown = |rect: Rect| Rect::new(rect.x - x, rect.y - y, rect.w, rect.h);
            targets.damage_others(index, self.dirty.iter().map(shown));

            for rect in targets.stale(index) {
                self.dirty
                    .add(Rect::new(rect.x + x, rect.y + y, rect.w, rect.h));
            }
        }
    }

    fn gpu_scanned_out(&mut self, fence: BorrowedFd<'_>, client: bool) {
        let Some(scanout) = &mut self.direct.scanout else {
            return;
        };

        let Some(index) = scanout.gpu.frame else {
            return;
        };

        if let Some(targets) = &mut scanout.gpu.targets {
            targets.rendered(index);

            if client {
                targets.unused(index);
            }
        }

        if !client && scanout.attach_fence(fence).is_err() {
            // No fence descriptor left: the composed frame cannot wait on the GPU.
            scanout.gpu.drop_targets();
        }

        scanout.trace_request(&mut self.trace, client);
    }
}

/// The currently shown swapchain image already shows the current scene.
pub(crate) fn gpu_shown_clean(state: &State) -> bool {
    state
        .direct
        .scanout
        .as_ref()
        .and_then(|scanout| scanout.gpu.targets.as_ref())
        .is_some_and(GpuTargets::shown_clean)
}
