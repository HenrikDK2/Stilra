//! One process row of the gauges: idle cost, memory, faults, disk and a combined score.

use super::series::{Key, Point, delta, seconds, slope_per_minute};
use crate::json::Value;
use crate::obj;
use crate::py::round;

/// One score point is 1% of a core, 100 MiB of PSS, 50 wakeups/s, 10 MiB/h written or
/// 0.1 MiB/min of RSS growth. Missing readings add nothing; shrinking adds nothing.
const MIB_PSS: f64 = 100.0;
const WAKEUPS: f64 = 50.0;
const MIB_WRITTEN_HOUR: f64 = 10.0;
const MIB_GROWTH_MIN: f64 = 0.1;

fn read(path: &'static str) -> impl Fn(&Value) -> Option<i64> {
    move |row| row.path(path).as_i64()
}

/// Context switches of every thread present at both ends, so exited threads do not reset it.
fn context_switches(points: &[Point]) -> Option<i64> {
    let mut previous = std::collections::HashMap::new();
    for (index, point) in points.iter().enumerate() {
        let mut current = std::collections::HashMap::new();
        for thread in point.row["threads"].items() {
            let key = (thread["tid"].as_i64()?, thread["started"].as_i64());
            let voluntary = thread["voluntary"].as_i64()?;
            let involuntary = thread["involuntary"].as_i64()?;
            let delta = if index == 0 {
                0_i64
            } else {
                let Some(&(first, second, total)) = previous.get(&key) else {
                    continue;
                };
                if voluntary < first || involuntary < second {
                    return None;
                }

                i64::checked_add(total, voluntary.checked_sub(first)?)?
                    .checked_add(involuntary.checked_sub(second)?)?
            };

            if current
                .insert(key, (voluntary, involuntary, delta))
                .is_some()
            {
                return None;
            }
        }

        previous = current;
    }

    if previous.is_empty() {
        return None;
    }

    previous
        .values()
        .try_fold(0i64, |sum, (_, _, delta)| sum.checked_add(*delta))
}

fn per(count: Option<i64>, window: f64, scale: f64) -> Value {
    count.map_or(Value::Null, |count| {
        Value::Float(round(count as f64 * scale / window, 3))
    })
}

/// Gauges of one process over its points, `None` when fewer than two samples span time.
pub(super) fn gauge(key: Key, points: &[Point], ticks: f64) -> Option<Value> {
    let window = seconds(points)?;
    let last = points.last()?.row;
    let cpu = delta(points, read("utime"))
        .zip(delta(points, read("stime")))
        .and_then(|(user, kernel)| user.checked_add(kernel));
    let cpu_percent = cpu
        .filter(|_| ticks > 0.0)
        .map(|ticks_used| round(100.0 * ticks_used as f64 / ticks / window, 3));
    let wakeups = context_switches(points);
    let written = delta(points, read("io_bytes.write_bytes"));
    let growth = slope_per_minute(points, read("rss_kib"));
    let pss = last["pss_kib"].as_f64().map(|kib| kib / 1024.0);
    let written_mib_hour = written.map(|bytes| bytes as f64 / 1_048_576.0 * 3600.0 / window);
    let score = cpu_percent.unwrap_or(0.0)
        + pss.unwrap_or(0.0) / MIB_PSS
        + wakeups.map_or(0.0, |count| count as f64 / window / WAKEUPS)
        + written_mib_hour.unwrap_or(0.0) / MIB_WRITTEN_HOUR
        + growth.map_or(0.0, |kib| (kib / 1024.0).max(0.0) / MIB_GROWTH_MIN);

    Some(obj! {
        "name" => &last["name"], "pid" => key.0, "samples" => points.len(), "window_s" => round(window, 3),
        "cpu_percent" => cpu_percent,
        "wakeups_per_s" => per(wakeups, window, 1.0),
        "rss_kib" => &last["rss_kib"], "pss_kib" => &last["pss_kib"],
        "rss_slope_kib_per_min" => growth.map(|slope| round(slope, 2)),
        "minor_faults_per_s" => per(delta(points, read("minor_faults")), window, 1.0),
        "major_faults_per_s" => per(delta(points, read("major_faults")), window, 1.0),
        "write_bytes_per_hour" => per(written, window, 3600.0),
        "write_syscalls_per_s" => per(delta(points, read("io_bytes.syscw")), window, 1.0),
        // /proc/PID/io has no fsync counter; syscw above bounds write-like calls.
        "fsync_count" => Value::Null,
        "score" => round(score, 3),
    })
}
