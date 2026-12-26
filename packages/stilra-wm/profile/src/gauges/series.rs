//! Per-process sample series: grouping by identity, counter deltas and a least-squares slope.

use crate::json::Value;
use std::collections::BTreeMap;

/// `(pid, start tick)`: a PID reused by another process is a different series.
pub(super) type Key = (i64, i64);

pub(super) struct Point<'a> {
    pub ns: i64,
    pub row: &'a Value,
}

/// Session processes of every sample whose time lies in `window` (all samples without one).
pub(super) fn group(
    samples: &[Value],
    window: Option<(i64, i64)>,
) -> BTreeMap<Key, Vec<Point<'_>>> {
    let mut series: BTreeMap<Key, Vec<Point>> = BTreeMap::new();

    for sample in samples {
        let ns = sample["mono_ns"].i();

        if window.is_some_and(|(start, end)| ns < start || ns > end) {
            continue;
        }

        for row in sample["processes"].items() {
            if let (Some(pid), Some(started)) = (row["pid"].as_i64(), row["started"].as_i64()) {
                series
                    .entry((pid, started))
                    .or_default()
                    .push(Point { ns, row });
            }
        }
    }

    series
}

pub(super) fn seconds(points: &[Point]) -> Option<f64> {
    let (first, last) = (points.first()?, points.last()?);
    let window = last.ns.checked_sub(first.ns)? as f64 / 1e9;

    (window > 0.0).then_some(window)
}

/// Counter growth from the first to the last point; `None` when unread or the counter reset.
pub(super) fn delta(points: &[Point], read: impl Fn(&Value) -> Option<i64>) -> Option<i64> {
    let first = read(points.first()?.row)?;
    let mut previous = first;
    for point in &points[1..] {
        let now = read(point.row)?;
        if now < previous {
            return None;
        }

        previous = now;
    }
    previous.checked_sub(first)
}

/// Least-squares slope of `read` per minute, over every point that has a reading.
pub(super) fn slope_per_minute(
    points: &[Point],
    read: impl Fn(&Value) -> Option<i64>,
) -> Option<f64> {
    let observed: Vec<(f64, f64)> = points
        .iter()
        .filter_map(|point| Some((point.ns as f64 / 6e10, read(point.row)? as f64)))
        .collect();

    if observed.len() < 2 {
        return None;
    }

    let count = observed.len() as f64;
    let mean_x = observed.iter().map(|point| point.0).sum::<f64>() / count;
    let mean_y = observed.iter().map(|point| point.1).sum::<f64>() / count;
    let spread: f64 = observed
        .iter()
        .map(|point| (point.0 - mean_x).powi(2))
        .sum();

    (spread > 0.0).then(|| {
        observed
            .iter()
            .map(|point| (point.0 - mean_x) * (point.1 - mean_y))
            .sum::<f64>()
            / spread
    })
}
