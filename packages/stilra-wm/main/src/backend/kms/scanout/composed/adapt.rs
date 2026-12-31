//! Adaptive swapchain depth: a third scanout image grows only when a frame found every
//! image busy, and is freed after a quiet period.
use super::Composed;
use crate::backend::kms::gpu_target;
use crate::backend::kms::scanout::Device;
use stilra_sys_vulkan::vk::{self, Canvas};

pub(super) fn scanout_format(fourcc: [u8; 4], hdr: bool) -> vk::Format {
    if hdr {
        vk::Format::XR30
    } else if fourcc == *b"XR24" {
        vk::Format::XR24
    } else {
        vk::Format::AR24
    }
}

impl Composed {
    /// Every image is busy: allocates and imports one more, up to `SWAPCHAIN`. A failure
    /// keeps the chain as is (the frame falls back to the dumb buffer).
    pub(super) fn grow(
        &mut self,
        device: &mut (impl Device + ?Sized),
        canvas: &mut Canvas,
        hdr: bool,
    ) {
        let Some(targets) = self.targets.as_mut() else {
            return;
        };

        if targets.count() >= gpu_target::SWAPCHAIN {
            return;
        }

        let Some((fourcc, modifiers)) =
            gpu_target::negotiate(&self.primary, self.any_modifier, hdr)
        else {
            return;
        };

        let allowed = (!modifiers.is_empty()).then_some(modifiers.as_slice());
        let format = scanout_format(fourcc, hdr);
        let Ok(index) = canvas.grow_scanout(format, allowed) else {
            return;
        };

        let grown = canvas
            .export(index)
            .and_then(|image| targets.grow(device, &image, fourcc));

        if grown.is_err() {
            canvas.shrink_scanout(index);
        } else {
            wm_profile_report::gauges::scanout::grew();
        }
    }

    /// Picks a slot after any idle image has been retired from both chains.
    pub(super) fn acquire(
        &mut self,
        adaptive: bool,
        shrink: impl FnOnce(usize) -> bool,
    ) -> Option<usize> {
        let targets = self.targets.as_mut()?;
        let candidate = targets.acquire()?;
        if adaptive && let Some(fb) = targets.settle(shrink) {
            self.retired.push(fb);
            return targets.acquire();
        }
        Some(candidate)
    }
}
