//! `VkResult` codes and their mapping to `io::Error`.
use std::io::{Error, Result};

/// `VK_SUCCESS`.
pub(super) const VK_SUCCESS: i32 = 0;

/// `VK_TIMEOUT`.
pub(super) const VK_TIMEOUT: i32 = 2;

/// Longest a fence wait blocks the calling thread. A submission can wait on a
/// client's implicit dma-buf fence that never signals.
pub(super) const FENCE_TIMEOUT_NS: u64 = 2_000_000_000;

/// `VK_ERROR_DEVICE_LOST`: reported as `BrokenPipe` so callers can reopen the device.
pub(super) const VK_ERROR_DEVICE_LOST: i32 = -4;

/// Converts a `VkResult` from `call` to an error unless it is `VK_SUCCESS`.
pub(super) fn check(code: i32, call: &str) -> Result<()> {
    if code == VK_SUCCESS {
        Ok(())
    } else if code == VK_ERROR_DEVICE_LOST {
        Err(Error::new(
            std::io::ErrorKind::BrokenPipe,
            format!("{call}: VK_ERROR_DEVICE_LOST"),
        ))
    } else {
        Err(Error::other(format!("{call}: VkResult {code}")))
    }
}

/// Like [`check`], reporting a fence wait that outlasted [`FENCE_TIMEOUT_NS`] as `TimedOut`.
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
