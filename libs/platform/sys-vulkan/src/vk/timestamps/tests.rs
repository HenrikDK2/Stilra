use super::{calibration::CALIBRATE_INTERVAL_NS, *};

const CLOCK: (f64, i128) = (1.0, 1_i128 << 36);

#[test]
fn calibration_reuses_cached_anchor_within_interval_with_drift_margin() {
    let mut cached = None;
    let mut calls = 0;
    let first = calibration::resolve(&mut cached, 1_000_000, CLOCK, (999_500, 1_000_100), || {
        calls += 1;
        Some(([1_000_000, 1_000_000], 500))
    });
    assert_eq!(calls, 1);
    assert_eq!(first, Some((1_000_000, 501)));

    // 100 ms later: still within 200 ms interval; reuses anchor and adds 100 ppm = 10_000 ns drift.
    let elapsed = 100_000_000;
    let second = calibration::resolve(
        &mut cached,
        1_000_000 + elapsed,
        CLOCK,
        (1_000_000 + elapsed - 500, 1_000_000 + elapsed + 100),
        || {
            calls += 1;
            Some(([0, 0], 0))
        },
    );
    assert_eq!(calls, 1, "must reuse cached calibration within 200 ms");
    assert_eq!(second, Some((1_000_000 + elapsed, 501 + elapsed / 10_000)));
}

#[test]
fn calibration_expires_after_interval() {
    let mut cached = Some(([1_000_000, 1_000_000], 500));
    let mut calls = 0;
    let at = 1_000_000 + CALIBRATE_INTERVAL_NS;
    let result = calibration::resolve(&mut cached, at, CLOCK, (at - 500, at + 100), || {
        calls += 1;
        Some(([at, at], 400))
    });
    assert_eq!(calls, 1, "must recalibrate at or past 200 ms interval");
    assert_eq!(result, Some((at, 401)));
}

#[test]
fn calibration_forces_recalibration_on_out_of_window_clock_jump() {
    let mut cached = Some(([1_000_000, 1_000_000], 500));
    let mut calls = 0;
    // Projected start is 1_000_000 (way before submitted_ns = 50_000_000): e.g. suspend/resume.
    let early = calibration::resolve(
        &mut cached,
        1_000_000,
        CLOCK,
        (50_000_000, 50_000_500),
        || {
            calls += 1;
            Some(([1_000_000, 50_000_100], 300))
        },
    );
    assert_eq!(calls, 1, "early out-of-window start must recalibrate");
    assert_eq!(early, Some((50_000_100, 301)));

    // Projected start exceeds observed_ns: forward jump must also recalibrate.
    let late = calibration::resolve(
        &mut cached,
        5_000_000,
        CLOCK,
        (50_001_000, 50_002_000),
        || {
            calls += 1;
            Some(([5_000_000, 50_001_500], 250))
        },
    );
    assert_eq!(calls, 2, "future out-of-window start must recalibrate");
    assert_eq!(late, Some((50_001_500, 251)));
}

#[test]
fn reset_count_shrinks_after_read_and_preserves_unsubmitted_high_water() {
    let mut reset_count = QUERIES as u32;
    // First frame resets the full pool.
    assert_eq!(next_reset_count(&mut reset_count, 0), QUERIES as u32);
    // Aborted frame (wrote 10, never read): next begin still resets full pool.
    assert_eq!(next_reset_count(&mut reset_count, 10), QUERIES as u32);
    // After confirmed read of 12 queries, next frame resets only 12.
    reset_count = 12;
    assert_eq!(next_reset_count(&mut reset_count, 0), 12);
    // If that frame wrote 20 and was discarded without read, next begin resets 20.
    reset_count = reset_count.max(20);
    assert_eq!(next_reset_count(&mut reset_count, 0), 20);
}
