//! The composed frame on the primary plane: a GPU target image waiting on its render
//! fence, or the backend's dumb buffer when the GPU renderer is off, lost or refused.
use super::{CursorImage, Device};
use crate::backend::kms::scanout::scan_out;

use crate::{
    backend::kms::gpu_target::{self, GpuTargets},
    render::planes::Slot,
    state::State,
};

use std::os::fd::BorrowedFd;
use stilra_sys_vulkan::vk::Canvas;
use wm_core::layout::Rect;
use wm_profile_report::gauges::scanout;

mod adapt;
use adapt::ComposedGrow;
pub(crate) use wm_scanout_model::composed::Composed;
#[cfg(feature = "unit-tests")]
use {
    super::{
        Scanout,
        request::{self, Assignment, Prop, Shown},
    },
    crate::render::planes::{Format, PlaneModel},
};
pub(crate) mod fake;

#[cfg(feature = "unit-tests")]
pub(super) mod tests;

pub(crate) fn has_gpu_target(state: &State) -> bool {
    state
        .direct
        .scanout
        .as_ref()
        .is_some_and(|s| s.gpu.frame.is_some())
}

pub(crate) fn owns_gpu_chain(state: &State) -> bool {
    state
        .direct
        .scanout
        .as_ref()
        .is_some_and(|scanout| scanout.gpu.targets.is_some())
}

/// Dumb composition replaces the Vulkan scanout chain with a private target.
/// Keep imported framebuffers until the replacement flip and retain any refusal
/// for the current renderer.
pub(crate) fn retire_gpu_targets_for_dumb(state: &mut State) {
    if let Some(scanout) = &mut state.direct.scanout {
        scanout.gpu.drop_targets();
    }
}

pub(crate) fn cancel_gpu_frame(state: &mut State) {
    if let Some(scanout) = &mut state.direct.scanout
        && let Some(index) = scanout.gpu.frame.take()
        && let Some(targets) = &mut scanout.gpu.targets
    {
        targets.unused(index);
    }
}

/// The renderer or the size of its images changed.
pub(crate) fn drop_gpu_targets(state: &mut State) {
    if let Some(scanout) = &mut state.direct.scanout {
        scanout.gpu.lose_targets();
    }
}

/// Picks the target image for a Vulkan frame, then builds its plane request.
/// Returns whether a client buffer took the primary plane.
pub(crate) fn gpu_scan_out(
    state: &mut State,
    device: &mut (impl Device + ?Sized),
    canvas: &mut Canvas,
    cursor: Option<CursorImage>,
) -> bool {
    let Some(scanout) = &mut state.direct.scanout else {
        return false;
    };

    if scanout
        .plane(Slot::Primary)
        .is_some_and(|plane| plane.fence)
    {
        scanout.gpu.ensure(
            device,
            canvas,
            &mut state.trace,
            state.render.output_color.is_some(),
        );
    }

    let hdr = state.render.output_color.is_some();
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

    scan_out(state, device, cursor).is_some()
}

/// Test audit: the image this frame rendered and each image's stale damage.
pub(crate) fn gpu_audit_view(state: &State) -> Option<(usize, Vec<Vec<wm_core::layout::Rect>>)> {
    let scanout = state.direct.scanout.as_ref()?;
    let targets = scanout.gpu.targets.as_ref()?;
    let frame = scanout.gpu.frame?;
    let stale = (0..targets.count()).map(|i| targets.stale(i).collect());

    Some((frame, stale.collect()))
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

/// Run after scene damage is complete and before coalescing for paint.
pub(crate) fn gpu_repair_damage(state: &mut State) {
    let Rect { x, y, .. } = state.drawn_area();
    let Some(scanout) = &mut state.direct.scanout else {
        return;
    };

    if let (Some(index), Some(targets)) = (scanout.gpu.frame, &mut scanout.gpu.targets) {
        let shown = |rect: Rect| Rect::new(rect.x - x, rect.y - y, rect.w, rect.h);
        targets.damage_others(index, state.dirty.iter().map(shown));

        for rect in targets.stale(index) {
            state
                .dirty
                .add(Rect::new(rect.x + x, rect.y + y, rect.w, rect.h));
        }
    }
}

/// Marks the selected image current and makes the scanout request wait on `fence`.
pub(crate) fn gpu_scanned_out(state: &mut State, fence: BorrowedFd<'_>, client: bool) {
    let Some(scanout) = &mut state.direct.scanout else {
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

    scanout.trace_request(&mut state.trace, client);
}
