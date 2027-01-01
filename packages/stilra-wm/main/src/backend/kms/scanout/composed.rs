//! The composed frame on the primary plane: a GPU target image waiting on its render
//! fence, or the backend's dumb buffer when the GPU renderer is off, lost or refused.
use super::{
    CursorImage, Device, Key, Scanout, key_index,
    request::{self, Assignment, Prop, Shown},
};

use crate::{
    backend::kms::gpu_target::{self, GpuTargets},
    prelude::*,
    render::planes::{Format, PlaneModel, Slot},
    state::State,
    trace::{Event, Trace},
};

use std::os::fd::{AsRawFd, BorrowedFd};
use stilra_sys_vulkan::vk::Canvas;
use wm_core::layout::Rect;
use wm_profile_report::gauges::scanout;

mod adapt;
mod fake;

#[cfg(feature = "unit-tests")]
pub(super) mod tests;

pub(crate) struct Composed {
    /// Primary plane formats, from `IN_FORMATS`.
    primary: Vec<Format>,
    any_modifier: bool,
    targets: Option<GpuTargets>,
    /// The image this frame renders into, while its request is built.
    frame: Option<usize>,
    /// Targets failed on this renderer (format, import or TEST_ONLY): dumb buffers.
    off: bool,
    hdr: bool,
    /// Framebuffers of dropped targets, freed after the next flip.
    retired: Vec<u32>,
}

impl Composed {
    pub(super) fn new(model: &PlaneModel) -> Self {
        Self {
            primary: model.primary.formats.clone(),
            any_modifier: model.any_modifier,
            targets: None,
            frame: None,
            off: false,
            hdr: false,
            retired: Vec::new(),
        }
    }

    /// The request shows a GPU image whose fence is not attached yet.
    pub(super) fn awaits_fence(&self, client: bool) -> bool {
        self.frame.is_some() && !client
    }

    pub(super) fn committed(&mut self) {
        if let Some(targets) = &mut self.targets {
            targets.committed();
        }

        self.frame = None;
    }

    pub(super) fn flipped(&mut self, device: &mut (impl Device + ?Sized)) {
        if let Some(targets) = &mut self.targets {
            targets.flipped();
        }

        for fb in self.retired.drain(..) {
            device.remove_fb(fb);
        }
    }

    /// TEST_ONLY refused `format` on `slot`: when that is the GPU target, composed
    /// frames go back to dumb buffers for this renderer.
    pub(super) fn refused(&mut self, slot: Slot, format: Format, trace: &mut Trace) {
        let Some(targets) = &self.targets else {
            return;
        };

        let ours = self
            .frame
            .is_some_and(|index| targets.format(index) == format);

        if slot == Slot::Primary && ours {
            trace.push(Event::Text("kms-gpu-targets off: TEST_ONLY refused".into()));
            self.off = true;
            self.drop_targets();
        }
    }

    /// Forgets the targets (device lost or refused); the backend's dumb buffers show
    /// composed frames until new targets exist. Framebuffers free after the next flip.
    pub(crate) fn drop_targets(&mut self) {
        if let Some(targets) = self.targets.take() {
            self.retired.extend(targets.fbs());
        }

        self.frame = None;
    }

    /// The renderer that made the targets is gone; the next one negotiates its own, even if
    /// this one could not use them.
    pub(crate) fn lose_targets(&mut self) {
        self.drop_targets();
        self.off = false;
    }

    /// Current and already retired targets, to keep until a replacement modeset.
    pub(super) fn into_framebuffers(mut self) -> Vec<u32> {
        self.drop_targets();
        self.retired
    }

    /// Creates the targets on first use: converts `canvas` to a scanout swapchain and
    /// imports its images. A failure keeps dumb buffers and is traced once.
    fn ensure(
        &mut self,
        device: &mut (impl Device + ?Sized),
        canvas: &mut Canvas,
        trace: &mut Trace,
        hdr: bool,
    ) {
        if self.hdr != hdr {
            self.drop_targets();
            self.off = false;
            self.hdr = hdr;
        }

        if self.targets.is_some() || self.off {
            return;
        }

        let result = gpu_target::negotiate(&self.primary, self.any_modifier, hdr)
            .ok_or_else(|| std::io::Error::other("no matching output format on the primary plane"))
            .and_then(|(fourcc, modifiers)| {
                let format = adapt::scanout_format(fourcc, hdr);
                let allowed = (!modifiers.is_empty()).then_some(modifiers.as_slice());
                canvas.make_scanout(format, allowed, gpu_target::initial())?;

                let images = (0..canvas.targets())
                    .map(|index| canvas.export(index))
                    .collect::<std::io::Result<Vec<_>>>()?;

                GpuTargets::new(device, &images, fourcc)
            });

        match result {
            Ok(targets) => {
                trace.push(Event::Text(targets.describe().into()));
                self.targets = Some(targets);
            }
            Err(error) => {
                stilra_log::warn!(
                    "kms",
                    "kms: GPU scanout targets unavailable ({error}); dumb buffers"
                );
                trace.push(Event::Text(format!("kms-gpu-targets off: {error}").into()));
                self.off = true;
            }
        }
    }
}

impl Scanout {
    /// The primary plane while composing: this frame's GPU image (fence attached after
    /// the render is submitted), or only a cleared fence over the dumb buffer.
    pub(super) fn push_composed(&mut self, plane: &super::KmsPlane) {
        let Some((targets, index)) = self.gpu.targets.as_ref().zip(self.gpu.frame) else {
            for prop in [Prop::SrcX, Prop::SrcY] {
                self.request.push(Assignment {
                    plane: plane.id,
                    prop,
                    value: 0,
                });
            }

            request::push_fence(&mut self.request, plane, None);
            return;
        };

        let shown = Shown {
            fb: targets.fb(index),
            source: targets.size,
            destination: targets.size,
            fence: None,
        };

        request::push_plane(&mut self.request, plane, self.crtc, Some(&shown));

        self.keys[key_index(plane.slot)] = Some(Key {
            plane: plane.id,
            surface: None,
            format: targets.format(index),
            source: targets.size,
            destination: targets.size,
        });
    }

    /// Points the primary plane's `IN_FENCE_FD` at a duplicate of `fence`, kept open
    /// until the request is committed.
    fn attach_fence(&mut self, fence: BorrowedFd<'_>) -> std::io::Result<()> {
        let Some(primary) = self.plane(Slot::Primary) else {
            return Ok(());
        };

        let fence = fence.try_clone_to_owned()?;
        let value = fence.as_raw_fd() as u64;

        let assignment = self.request.iter_mut().find(|assignment| {
            assignment.plane == primary.id && assignment.prop == Prop::InFenceFd
        });

        if let Some(Assignment { value: slot, .. }) = assignment {
            *slot = value;
            self.fences.push(fence);
        }

        Ok(())
    }

    /// Traces the request when it differs from the last traced one.
    pub(super) fn trace_request(&mut self, trace: &mut Trace, client: bool) {
        if self.request == self.traced || !trace.enabled() {
            return;
        }

        let source = match (client, self.gpu.frame) {
            (true, _) => "client",
            (false, Some(_)) => "gpu",
            (false, None) => "composed",
        };

        let planes = request::describe(&self.request, &self.planes);
        trace.push(Event::Text(format!("kms primary={source}{planes}").into()));
        self.traced.clone_from(&self.request);
    }
}

impl State {
    pub(crate) fn has_gpu_target(&self) -> bool {
        self.direct
            .scanout
            .as_ref()
            .is_some_and(|s| s.gpu.frame.is_some())
    }

    pub(crate) fn owns_gpu_chain(&self) -> bool {
        self.direct
            .scanout
            .as_ref()
            .is_some_and(|scanout| scanout.gpu.targets.is_some())
    }

    /// Dumb composition replaces the Vulkan scanout chain with a private target.
    /// Keep imported framebuffers until the replacement flip and retain any refusal
    /// for the current renderer.
    pub(crate) fn retire_gpu_targets_for_dumb(&mut self) {
        if let Some(scanout) = &mut self.direct.scanout {
            scanout.gpu.drop_targets();
        }
    }

    pub(crate) fn cancel_gpu_frame(&mut self) {
        if let Some(scanout) = &mut self.direct.scanout
            && let Some(index) = scanout.gpu.frame.take()
            && let Some(targets) = &mut scanout.gpu.targets
        {
            targets.unused(index);
        }
    }

    /// The renderer or the size of its images changed.
    pub(crate) fn drop_gpu_targets(&mut self) {
        if let Some(scanout) = &mut self.direct.scanout {
            scanout.gpu.lose_targets();
        }
    }

    /// Picks the target image for a Vulkan frame, then builds its plane request.
    /// Returns whether a client buffer took the primary plane.
    pub(crate) fn gpu_scan_out(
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

    /// Test audit: the image this frame rendered and each image's stale damage.
    pub(crate) fn gpu_audit_view(&self) -> Option<(usize, Vec<Vec<wm_core::layout::Rect>>)> {
        let scanout = self.direct.scanout.as_ref()?;
        let targets = scanout.gpu.targets.as_ref()?;
        let frame = scanout.gpu.frame?;
        let stale = (0..targets.count()).map(|i| targets.stale(i).collect());

        Some((frame, stale.collect()))
    }

    /// The currently shown swapchain image already shows the current scene.
    pub(crate) fn gpu_shown_clean(&self) -> bool {
        self.direct
            .scanout
            .as_ref()
            .and_then(|scanout| scanout.gpu.targets.as_ref())
            .is_some_and(GpuTargets::shown_clean)
    }

    /// Run after scene damage is complete and before coalescing for paint.
    pub(crate) fn gpu_repair_damage(&mut self) {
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

    /// Marks the selected image current and makes the scanout request wait on `fence`.
    pub(crate) fn gpu_scanned_out(&mut self, fence: BorrowedFd<'_>, client: bool) {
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
