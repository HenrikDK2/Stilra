//! Test time scaling.

use std::{num::NonZeroU32, sync::OnceLock};

/// `WM_TEST_TIME_SCALE`: positive integer divisor for product timeouts.
/// Tests set it to run real-time waits fast. 1 when unset or invalid.
/// Read once per process.
///
/// ```text
/// use std::time::Duration;
///
/// let timeout = Duration::from_secs(5) / stilra_os_api::time::scale();
/// assert!(timeout <= Duration::from_secs(5));
/// ```
#[inline]
pub fn scale() -> u32 {
    static SCALE: OnceLock<NonZeroU32> = OnceLock::new();

    if !stilra_sys::test_switch::ENABLED {
        return 1;
    }

    SCALE
        .get_or_init(|| {
            stilra_sys::test_string!("WM_TEST_TIME_SCALE")
                .and_then(|value| value.parse().ok())
                .unwrap_or(NonZeroU32::MIN)
        })
        .get()
}
