//! One measured launch: wall time to the first mapped frame, CPU or instructions.

use crate::common::Result;
use crate::compile::measure::perf_available;
use crate::stress::instructions::Counter;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;

#[derive(Clone, Debug, Default)]
pub(super) struct Run {
    pub wall_ms: f64,
    pub cpu_ms: Option<f64>,
    pub wm_cpu_ms: Option<f64>,
    pub cpu_observation_delay_ms: Option<f64>,
    pub instructions: Option<u64>,
    /// After the applied commit, not startup: pacing, app work, wm settle and dump polling.
    pub settle: Vec<super::phase::Phase>,
    pub phases: Vec<super::phase::Phase>,
}

/// Drops the page cache when the kernel allows it; otherwise cold means a fresh XDG cache only.
pub(super) fn drop_caches() -> bool {
    static ALLOWED: OnceLock<bool> = OnceLock::new();

    let _ = Command::new("sync").status();

    // perf-ok: one write per cold run, outside the measured interval
    fs::write("/proc/sys/vm/drop_caches", "3").is_ok() && *ALLOWED.get_or_init(|| true)
}

pub(super) fn counter(pid: u32, dir: &Path) -> Result<Option<Counter>> {
    static PERF: OnceLock<bool> = OnceLock::new();
    if !*PERF.get_or_init(perf_available) {
        return Ok(None);
    }
    Counter::for_startup(pid, dir.join(format!("perf-{pid}.txt"))).map(Some)
}

/// Median and relative half-IQR (percent) of `values`.
pub(super) fn median_noise(values: &[f64]) -> (f64, f64) {
    if values.is_empty() {
        return (0.0, 0.0);
    }

    let mut sorted = values.to_vec();
    sorted.sort_unstable_by(f64::total_cmp);
    let at = |fraction: f64| {
        let position = fraction * (sorted.len() - 1) as f64;
        let (low, high) = (position.floor() as usize, position.ceil() as usize);

        sorted[low] + (sorted[high] - sorted[low]) * (position - low as f64)
    };
    let median = at(0.5);
    let noise = if median > 0.0 {
        (at(0.75) - at(0.25)) / 2.0 / median * 100.0
    } else {
        0.0
    };

    (median, noise)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn median_and_noise() {
        let (median, noise) = median_noise(&[10.0, 12.0, 11.0, 30.0, 10.5]);

        assert_eq!(median, 11.0);
        assert!((noise - 6.82).abs() < 0.1, "{noise}");
        assert_eq!(median_noise(&[]), (0.0, 0.0));
    }
}
