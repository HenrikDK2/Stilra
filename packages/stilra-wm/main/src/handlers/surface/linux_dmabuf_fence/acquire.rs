//! Acquire fences of deferred dma-buf commits.

use super::*;

/// Test switch `WM_TEST_FRAME_PROFILE_DELAY=acquire`: fake-KMS profiles delay the acquire.
pub(super) fn acquire_delay() -> bool {
    stilra_sys::test_var!("WM_TEST_FRAME_PROFILE_DELAY").is_some_and(|v| v == "acquire")
}

// Use a pollable timer for the fake KMS fixture. The real deferred-commit queue
// sees the same readiness transitions as it would with a sync file.
pub(super) fn test_acquire(poll: &Poll) -> io::Result<OwnedFd> {
    let timer = Timer::new()?;
    let fd = timer.as_fd().try_clone_to_owned()?;
    poll.watch(fd.as_fd(), TOKEN)?;
    timer.set(20_000_000)?;

    Ok(fd)
}

/// The implicit write fence of a dma-buf, watched by `poll`, or `None`
/// once its rendering finished.
pub(super) fn pending_acquire(
    acquire: Acquire,
    image: Option<&Image>,
    poll: &Poll,
    gpu_reader: bool,
) -> (io::Result<Option<OwnedFd>>, ShownAcquire<OwnedFd>) {
    let waiter = if gpu_reader {
        FenceWaiter::Reader
    } else {
        FenceWaiter::Compositor
    };

    match acquire.wait(waiter, poll) {
        Ok(Some(explicit)) => (Ok(explicit.wait), explicit.shown),
        Ok(None) => (implicit_fence(image, poll), ShownAcquire::Implicit),
        Err(error) => (Err(error), ShownAcquire::Implicit),
    }
}

/// A fence still pending after this long is dropped: the commit applies as if it had none.
const FENCE_TIMEOUT_NS: u64 = 1_000_000_000;

pub(super) fn fence_timeout(poll: &Poll) -> Option<Timer> {
    let timer = Timer::registered(poll, TOKEN).ok()?;
    timer.set(FENCE_TIMEOUT_NS).ok()?;

    Some(timer)
}

pub(super) fn implicit_fence(
    image: Option<&Image>,
    poll: &stilra_sys::event::Poll,
) -> io::Result<Option<OwnedFd>> {
    // GPU dma-bufs gate the commit on the implicit write fence too.
    // opt-switch: owner=lead since=2026-12-16
    let gpu = stilra_sys::opt!("gpu-implicit-fence");
    let Some(image) = image.filter(|image| gpu || image.map.is_some()) else {
        return Ok(None);
    };

    let fd = match export_sync_file(image.fd.as_fd(), Access::Read) {
        Ok(fd) => fd,
        // Kernels without the ioctl keep the old behavior for GPU buffers: the renderer waits.
        Err(_) if image.map.is_none() => return Ok(None),
        Err(error) => return Err(error),
    };

    if sync_file_ready(fd.as_fd())? {
        return Ok(None);
    }

    poll.watch(fd.as_fd(), TOKEN)?;
    Ok(Some(fd))
}
