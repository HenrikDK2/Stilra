//! `VkResult` codes and their mapping to `io::Error`.
use std::io::{Error, Result};
use std::os::fd::{FromRawFd, OwnedFd};

/// `VK_SUCCESS`.
pub(super) const VK_SUCCESS: i32 = 0;

/// `VK_TIMEOUT`.
pub(super) const VK_TIMEOUT: i32 = 2;

/// Longest a fence wait blocks the calling thread. A submission can wait on a
/// client's implicit dma-buf fence that never signals.
pub(super) const FENCE_TIMEOUT_NS: u64 = 2_000_000_000;

/// `VK_ERROR_DEVICE_LOST`: reported as `BrokenPipe` so callers can reopen the device.
pub(super) const VK_ERROR_DEVICE_LOST: i32 = -4;

/// `VK_ERROR_OUT_OF_HOST_MEMORY`, `VK_ERROR_OUT_OF_DEVICE_MEMORY` and
/// `VK_ERROR_TOO_MANY_OBJECTS`: reported as `OutOfMemory`, since they can pass.
const VK_ERRORS_EXHAUSTED: [i32; 3] = [-1, -2, -10];

/// Converts a `VkResult` from `call` to an error unless it is `VK_SUCCESS`.
#[inline]
pub(super) fn check(code: i32, call: &str) -> Result<()> {
    if code == VK_SUCCESS {
        Ok(())
    } else {
        Err(failure(code, call))
    }
}

/// Builds the error for a failed call, out of line so [`check`] stays one branch.
#[cold]
#[inline(never)]
fn failure(code: i32, call: &str) -> Error {
    if code == VK_ERROR_DEVICE_LOST {
        Error::new(
            std::io::ErrorKind::BrokenPipe,
            format!("{call}: VK_ERROR_DEVICE_LOST"),
        )
    } else if VK_ERRORS_EXHAUSTED.contains(&code) {
        Error::new(
            std::io::ErrorKind::OutOfMemory,
            format!("{call}: VkResult {code}"),
        )
    } else {
        Error::other(format!("{call}: VkResult {code}"))
    }
}

/// Exports a `SYNC_FD` semaphore payload. A successful `-1` means it has already signaled.
/// Use the spare descriptor on export failure because the work is already queued.
///
/// # Safety
/// A nonnegative descriptor written by `export` on success must transfer ownership.
pub(super) unsafe fn export_sync_file(
    mut export: impl FnMut(&mut i32) -> i32,
) -> Result<Option<OwnedFd>> {
    let fd = stilra_sys::file_limit::with_spare(|| {
        let mut fd = i32::MIN;
        check(export(&mut fd), "vkGetSemaphoreFdKHR")?;
        Ok(fd)
    })?;

    match fd {
        -1 => Ok(None),
        // SAFETY: the successful SYNC_FD export transfers ownership of this descriptor.
        0.. => Ok(Some(unsafe { OwnedFd::from_raw_fd(fd) })),
        _ => Err(Error::other("vkGetSemaphoreFdKHR: invalid SYNC_FD")),
    }
}

/// Like [`check`], reporting a fence wait that outlasted [`FENCE_TIMEOUT_NS`] as `TimedOut`.
#[inline]
pub(super) fn check_wait(code: i32, call: &str) -> Result<()> {
    if code == VK_TIMEOUT {
        Err(Error::new(
            std::io::ErrorKind::TimedOut,
            format!("{call}: fence not signalled in time"),
        ))
    } else {
        check(code, call)
    }
}

#[cfg(test)]
mod tests;
