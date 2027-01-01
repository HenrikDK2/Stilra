//! GPU frames of a headless `--kms-fake` run: the fake device commits and flips at once.
use crate::backend::kms::scanout::composed::{gpu_scan_out, gpu_scanned_out};
use crate::backend::kms::scanout::fake_cursor::fake_cursor;
use crate::state::State;
use std::os::fd::BorrowedFd;
use stilra_sys_vulkan::vk::Canvas;

/// Before recording the frame.
pub(crate) fn gpu_scan_out_fake(state: &mut State, canvas: &mut Canvas) -> bool {
    let Some(mut device) = state.direct.scanout.as_mut().and_then(|s| s.fake.take()) else {
        return false;
    };

    let cursor = fake_cursor(state);
    let client = gpu_scan_out(state, &mut device, canvas, Some(cursor));

    let scanout = state
        .direct
        .scanout
        .as_mut()
        .expect("scanout survives a frame");
    scanout.fake = Some(device);

    client
}

/// After its submit: commit and flip at once.
pub(crate) fn gpu_scanned_out_fake(state: &mut State, fence: BorrowedFd<'_>, client: bool) {
    if state
        .direct
        .scanout
        .as_ref()
        .is_none_or(|s| s.fake.is_none())
    {
        return;
    }

    gpu_scanned_out(state, fence, client);

    let scanout = state.direct.scanout.as_mut().expect("checked above");
    let mut device = scanout.fake.take().expect("checked above");
    scanout.committed();
    scanout.flipped(&mut device);
    scanout.fake = Some(device);
}
