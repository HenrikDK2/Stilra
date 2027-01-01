//! Adaptive swapchain depth: a third scanout image grows only when a frame found every
//! image busy, and is freed after a quiet period.
use super::Composed;
use crate::backend::kms::gpu_target;
use crate::backend::kms::scanout::Device;
use stilra_sys_vulkan::vk::Canvas;
use wm_scanout_model::composed::scanout_format;

/// Deepening the chain of a [`Composed`].
pub(in crate::backend::kms) trait ComposedGrow {
    /// Every image is busy: allocates and imports one more, up to `SWAPCHAIN`. A failure
    /// keeps the chain as is (the frame falls back to the dumb buffer).
    fn grow(&mut self, device: &mut (impl Device + ?Sized), canvas: &mut Canvas, hdr: bool);
}

impl ComposedGrow for Composed {
    fn grow(&mut self, device: &mut (impl Device + ?Sized), canvas: &mut Canvas, hdr: bool) {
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
}
