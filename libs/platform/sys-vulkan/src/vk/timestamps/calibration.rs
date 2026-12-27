//! Amortized device-to-monotonic calibration with drift margin and clock-jump validation.

/// Reuse a calibrated device/monotonic anchor for up to 200 ms (5 Hz instead of 120 Hz).
pub(super) const CALIBRATE_INTERVAL_NS: u64 = 200_000_000;
/// Conservative 100 ppm drift margin added to cached calibration uncertainty.
const DRIFT_PPM_DIVISOR: u64 = 10_000;

fn project(
    ([device, cpu], deviation): ([u64; 2], u64),
    tick0: u64,
    (period, wrap): (f64, i128),
    drift_ns: u64,
) -> Option<(u64, u64)> {
    let half = wrap / 2;
    let delta = (i128::from(tick0) - i128::from(device) + half).rem_euclid(wrap) - half;
    let start = i128::from(cpu) + (delta as f64 * period).round() as i128;
    let uncertainty = deviation
        .saturating_add(period.ceil() as u64)
        .saturating_add(drift_ns);
    Some((u64::try_from(start).ok()?, uncertainty))
}

/// Resolves `(start_ns, uncertainty_ns)` for `tick0`, reusing `cached` within
/// `CALIBRATE_INTERVAL_NS` unless the projected timestamp falls outside `[submitted_ns - margin, observed_ns]`.
pub(super) fn resolve(
    cached: &mut Option<([u64; 2], u64)>,
    tick0: u64,
    clock: (f64, i128),
    (submitted_ns, observed_ns): (u64, u64),
    mut calibrate: impl FnMut() -> Option<([u64; 2], u64)>,
) -> Option<(u64, u64)> {
    if let Some(anchor @ ([_, cached_cpu_ns], _)) = *cached
        && let Some(elapsed_ns) = observed_ns.checked_sub(cached_cpu_ns)
        && elapsed_ns < CALIBRATE_INTERVAL_NS
        && let Some((start_ns, uncertainty_ns)) =
            project(anchor, tick0, clock, elapsed_ns / DRIFT_PPM_DIVISOR)
        && start_ns >= submitted_ns.saturating_sub(uncertainty_ns)
        && start_ns <= observed_ns
    {
        return Some((start_ns, uncertainty_ns));
    }

    let fresh = calibrate();
    *cached = fresh;
    fresh.and_then(|anchor| project(anchor, tick0, clock, 0))
}
