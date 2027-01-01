//! GPU frames of a headless `--kms-fake` run: the fake device commits and flips at once.
use crate::backend::kms::scanout::composed::ScanoutComposedState;
use crate::render::gpu::targets::GpuTargetState;
use crate::{backend::kms::scanout::fake_cursor::fake_cursor, state::State};
use std::os::fd::BorrowedFd;
use stilra_sys_vulkan::vk::Canvas;

/// Composed fake behaviour of the compositor.
pub(crate) trait ComposedFakeState {
    /// Before recording the frame.
    fn gpu_scan_out_fake(&mut self, canvas: &mut Canvas) -> bool;
    /// After its submit: commit and flip at once.
    fn gpu_scanned_out_fake(&mut self, fence: BorrowedFd<'_>, client: bool);
}

impl ComposedFakeState for State {
    fn gpu_scan_out_fake(&mut self, canvas: &mut Canvas) -> bool {
        let Some(mut device) = self.direct.scanout.as_mut().and_then(|s| s.fake.take()) else {
            return false;
        };

        let cursor = fake_cursor(self);
        let client = self.gpu_scan_out(&mut device, canvas, Some(cursor));

        let scanout = self
            .direct
            .scanout
            .as_mut()
            .expect("scanout survives a frame");
        scanout.fake = Some(device);

        client
    }

    fn gpu_scanned_out_fake(&mut self, fence: BorrowedFd<'_>, client: bool) {
        if self
            .direct
            .scanout
            .as_ref()
            .is_none_or(|s| s.fake.is_none())
        {
            return;
        }

        self.gpu_scanned_out(fence, client);

        let scanout = self.direct.scanout.as_mut().expect("checked above");
        let mut device = scanout.fake.take().expect("checked above");
        scanout.committed();
        scanout.flipped(&mut device);
        scanout.fake = Some(device);
    }
}
