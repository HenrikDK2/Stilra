//! The composed frame on the primary plane: a GPU target image waiting on its render
//! fence, or the backend's dumb buffer when the GPU renderer is off, lost or refused.
use super::{CursorImage, Device};
use crate::backend::kms::scanout::KmsScanoutState;
#[cfg(feature = "unit-tests")]
use crate::render::views::frame::ViewsFrameState as _;

use crate::{
    backend::kms::gpu_target::{
        GpuTargets, {self},
    },
    render::planes::Slot,
    state::State,
};

use stilra_sys_vulkan::vk::Canvas;
#[cfg(feature = "unit-tests")]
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
