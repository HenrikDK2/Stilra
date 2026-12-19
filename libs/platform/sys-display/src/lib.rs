//! Display and input device access: DRM/KMS, device discovery and VT sessions, evdev.
//!
//! Split from `stilra-sys` so crates that never touch display hardware build without it.
#![expect(
    unsafe_code,
    reason = "This crate owns the safe wrappers for the display and input device interfaces."
)]

pub mod device;
pub mod drm;
pub mod evdev;

/// Retry a syscall returning `i32` while it fails with `EINTR`.
///
/// Async-signal-safe: reads thread-local `errno` without allocating or locking.
pub(crate) fn retry_eintr(mut call: impl FnMut() -> i32) -> std::io::Result<i32> {
    loop {
        match stilra_sys::syscall::check(call()) {
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            other => return other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::retry_eintr;
    use std::io::ErrorKind;

    unsafe extern "C" {
        fn __errno_location() -> *mut i32;
    }

    const EINTR: i32 = 4;
    const EINVAL: i32 = 22;

    #[test]
    fn retry_eintr_retries_until_success() {
        let mut attempts = 0;
        let value = retry_eintr(|| {
            attempts += 1;
            if attempts < 3 {
                // SAFETY: test thread writes its own thread-local errno.
                unsafe { *__errno_location() = EINTR };
                -1
            } else {
                42
            }
        })
        .unwrap();
        assert_eq!(value, 42);
        assert_eq!(attempts, 3);
    }

    #[test]
    fn retry_eintr_returns_non_eintr_errors_immediately() {
        let mut attempts = 0;
        let err = retry_eintr(|| {
            attempts += 1;
            // SAFETY: test thread writes its own thread-local errno.
            unsafe { *__errno_location() = EINVAL };
            -1
        })
        .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::InvalidInput);
        assert_eq!(attempts, 1);
    }
}
