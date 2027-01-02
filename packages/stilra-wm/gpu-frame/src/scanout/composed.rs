//! The composed frame on the primary plane: a GPU target image waiting on its render
//! fence, or the backend's dumb buffer when the GPU renderer is off, lost or refused.
use crate::scanout::KmsScanoutState;
use wm_kms_scanout::scanout::device::Device;
use wm_kms_scanout::scanout::request::CursorImage;

use wm_kms_scanout::gpu_target::{
    GpuTargets, {self},
};
use wm_kms_scanout::planes::Slot;
use wm_state::State;

use stilra_sys_vulkan_canvas::Canvas;
use wm_profile_report_api::scanout;

use adapt::ComposedGrow;
pub mod adapt;
pub use wm_scanout_model::composed::Composed;
pub mod fake;

/// Scanout composed behaviour of the compositor.
pub trait ScanoutComposedState {
    /// Picks the target image for a Vulkan frame, then builds its plane request.
    /// Returns whether a client buffer took the primary plane.
    fn gpu_scan_out(
        &mut self,
        device: &mut (impl Device + ?Sized),
        canvas: &mut Canvas,
        cursor: Option<CursorImage>,
    ) -> bool;
}

impl ScanoutComposedState for State {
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
}
