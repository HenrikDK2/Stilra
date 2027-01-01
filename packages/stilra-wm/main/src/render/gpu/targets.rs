//! The GPU target chain of the composed frame: state the renderer reads and updates without
//! building a plane request.
use crate::render::views::frame::ViewsFrameState as _;
use crate::state::State;
use std::os::fd::BorrowedFd;
use wm_core::layout::Rect;
use wm_kms::gpu_target::GpuTargets;

pub(crate) trait GpuTargetState {
    fn has_gpu_target(&self) -> bool;
    fn owns_gpu_chain(&self) -> bool;
    /// Dumb composition replaces the Vulkan scanout chain with a private target.
    /// Keep imported framebuffers until the replacement flip and retain any refusal
    /// for the current renderer.
    fn retire_gpu_targets_for_dumb(&mut self);
    fn cancel_gpu_frame(&mut self);
    /// The renderer or the size of its images changed.
    fn drop_gpu_targets(&mut self);
    /// Test audit: the image this frame rendered and each image's stale damage.
    fn gpu_audit_view(&self) -> Option<(usize, Vec<Vec<wm_core::layout::Rect>>)>;
    /// Run after scene damage is complete and before coalescing for paint.
    fn gpu_repair_damage(&mut self);
    /// Marks the selected image current and makes the scanout request wait on `fence`.
    fn gpu_scanned_out(&mut self, fence: BorrowedFd<'_>, client: bool);
}

impl GpuTargetState for State {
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
