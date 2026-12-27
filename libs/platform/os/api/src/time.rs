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

/// Convert a gesture interval into real nanoseconds at the given test clock rate.
pub fn interval_ns(duration: u64, rate: u32) -> u64 {
    (duration / u64::from(rate.max(1))).max(u64::from(duration != 0))
}

/// Sample a monotonic animation clock at the same rate as the scaled gesture intervals.
pub fn animation_ns(now: u64, rate: u32) -> u64 {
    now.saturating_mul(u64::from(rate.max(1)))
}

#[test]
fn scaled_real_intervals_and_animation_time_agree() {
    for rate in [1, 2, 4, 8] {
        assert_eq!(animation_ns(interval_ns(120, rate), rate), 120);
    }

    assert_eq!(interval_ns(1, u32::MAX), 1);
    assert_eq!(interval_ns(0, u32::MAX), 0);
    assert_eq!(animation_ns(u64::MAX, 2), u64::MAX);
}
