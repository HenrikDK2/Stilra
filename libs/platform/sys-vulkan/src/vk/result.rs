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

/// `VK_ERROR_OUT_OF_HOST_MEMORY`, `VK_ERROR_OUT_OF_DEVICE_MEMORY` and
/// `VK_ERROR_TOO_MANY_OBJECTS`: reported as `OutOfMemory`, since they can pass.
const VK_ERRORS_EXHAUSTED: [i32; 3] = [-1, -2, -10];

/// Converts a `VkResult` from `call` to an error unless it is `VK_SUCCESS`.
pub(super) fn check(code: i32, call: &str) -> Result<()> {
    if code == VK_SUCCESS {
        Ok(())
    } else if code == VK_ERROR_DEVICE_LOST {
        Err(Error::new(
            std::io::ErrorKind::BrokenPipe,
            format!("{call}: VK_ERROR_DEVICE_LOST"),
        ))
    } else if VK_ERRORS_EXHAUSTED.contains(&code) {
        Err(Error::new(
            std::io::ErrorKind::OutOfMemory,
            format!("{call}: VkResult {code}"),
        ))
    } else {
        Err(Error::other(format!("{call}: VkResult {code}")))
    }
}

/// Returns the descriptor `export`, a `vkGetSemaphoreFdKHR` call, writes, or -1. The work it
/// belongs to is already queued, so a process without a free descriptor gives up its spare
/// one: an error here costs the renderer.
pub(super) fn export_sync_file(mut export: impl FnMut(&mut i32) -> i32) -> Result<i32> {
    stilra_sys::file_limit::with_spare(|| {
        let mut fd = -1;
        check(export(&mut fd), "vkGetSemaphoreFdKHR").map(|()| fd)
    })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fence_export_without_a_free_descriptor_is_tried_again_on_the_spare_one() {
        let refused = VK_ERRORS_EXHAUSTED[2];
        // As the session does at startup; it holds one descriptor back.
        stilra_sys::file_limit::raise_to_hard().unwrap();
        let mut calls = 0;
        let fd = export_sync_file(|fd| {
            calls += 1;
            if calls == 1 {
                return refused;
            }
            *fd = 7;
            VK_SUCCESS
        });
        assert_eq!((fd.unwrap(), calls), (7, 2));

        // No spare is left: the renderer may come back after such a shortage.
        let error = export_sync_file(|_| refused).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::OutOfMemory);
        let error = export_sync_file(|_| VK_ERROR_DEVICE_LOST).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe);
    }
}
