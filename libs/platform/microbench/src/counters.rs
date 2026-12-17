//! Per-sample resource counters: allocations, context switches and syscalls per iteration.
//!
//! Context switches are always read (they flag samples the scheduler interrupted); the rest is
//! opt-in with `--counters`, which turns on the counting allocator of [`CountingAlloc`] (install
//! it with `#[global_allocator]`; without it allocation counts read zero). Counters a process
//! registers with `bench_host::register_extra` (simulated GPU work in render benches) follow.
//!
//! [`CountingAlloc`]: stilra_sys::bench_host::CountingAlloc

use crate::stats::median;
use std::fmt::Write as _;
use stilra_sys::bench_host::{self as host, EXTRA_MAX};

/// Metric names, in report order.
pub const METRICS: [&str; 6] = ["allocs", "bytes", "peak", "vcsw", "syscalls", "vram_sim"];

fn metric_names() -> impl Iterator<Item = &'static str> {
    METRICS
        .into_iter()
        .chain(host::extra_names().iter().copied())
}

/// Counters at one instant.
#[derive(Clone, Copy, Default)]
pub struct Snapshot {
    allocs: u64,
    bytes: u64,
    vcsw: u64,
    invol: u64,
    syscalls: Option<u64>,
    extra: [u64; EXTRA_MAX],
}

/// What one sample cost, per iteration; `peak` is the live bytes of one extra call.
#[derive(Clone, Copy, Default)]
pub struct Reading {
    pub allocs: f64,
    pub bytes: f64,
    pub peak: f64,
    pub vcsw: f64,
    pub syscalls: Option<f64>,
    /// Simulated VRAM bytes one extra call held at peak, when a probe is registered.
    pub vram: Option<f64>,
    /// Registered extra counters per iteration, in `extra_names` order.
    pub extra: [f64; EXTRA_MAX],
    /// The scheduler took the CPU away during the sample.
    pub preempted: bool,
}

pub struct Meter {
    full: bool,
    /// Syscalls the snapshot itself adds between two reads.
    overhead: u64,
}

impl Meter {
    pub fn new(full: bool) -> Meter {
        host::count_allocations(full);
        let mut meter = Meter { full, overhead: 0 };

        if full {
            let (first, second) = (syscalls(), syscalls());
            meter.overhead = second.zip(first).map_or(0, |(b, a)| b.saturating_sub(a));
        }

        meter
    }

    pub fn full(&self) -> bool {
        self.full
    }

    pub fn snapshot(&self) -> Snapshot {
        let (vcsw, invol) = host::context_switches().unwrap_or_default();
        let (allocs, bytes) = host::allocation_totals();

        Snapshot {
            allocs,
            bytes,
            vcsw,
            invol,
            syscalls: if self.full { syscalls() } else { None },
            extra: host::extra_totals(),
        }
    }

    /// The counters between two snapshots, per iteration.
    pub fn reading(&self, before: Snapshot, after: Snapshot, iters: u64, peak: u64) -> Reading {
        let per = |delta: u64| delta as f64 / iters as f64;
        let syscalls = after
            .syscalls
            .zip(before.syscalls)
            .map(|(after, before)| per(after.saturating_sub(before).saturating_sub(self.overhead)));

        Reading {
            allocs: per(after.allocs - before.allocs),
            bytes: per(after.bytes - before.bytes),
            peak: peak as f64,
            vcsw: per(after.vcsw - before.vcsw),
            syscalls,
            vram: None,
            extra: std::array::from_fn(|i| per(after.extra[i].saturating_sub(before.extra[i]))),
            preempted: after.invol > before.invol,
        }
    }
}

/// `read` plus `write` syscalls of this process (`/proc/self/io`), when accounting is on.
fn syscalls() -> Option<u64> {
    use std::io::Read;

    // A stack buffer keeps the read itself out of the allocation counts.
    let mut buffer = [0u8; 512];
    let length = std::fs::File::open("/proc/self/io")
        .ok()?
        .read(&mut buffer)
        .ok()?;
    let text = std::str::from_utf8(&buffer[..length]).ok()?;
    let field = |key: &str| -> Option<u64> {
        text.lines()
            .find_map(|line| line.strip_prefix(key))?
            .trim()
            .parse()
            .ok()
    };

    Some(field("syscr:")? + field("syscw:")?)
}

/// The readings of one arm over its samples.
#[derive(Default)]
pub struct Series {
    /// Samples the scheduler interrupted.
    pub preempted: u64,
    readings: Vec<Reading>,
}

impl Series {
    pub fn push(&mut self, reading: Reading) {
        self.preempted += u64::from(reading.preempted);
        self.readings.push(reading);
    }

    /// Values of metric `name` per sample; empty when it was not measured.
    fn values(&self, name: &str) -> Vec<f64> {
        self.readings
            .iter()
            .filter_map(|reading| match name {
                "allocs" => Some(reading.allocs),
                "bytes" => Some(reading.bytes),
                "peak" => Some(reading.peak),
                "vcsw" => Some(reading.vcsw),
                "vram_sim" => reading.vram,
                "syscalls" => reading.syscalls,
                extra => host::extra_names()
                    .iter()
                    .position(|known| *known == extra)
                    .map(|index| reading.extra[index]),
            })
            .collect()
    }

    /// JSON members after the `ns` array: `,"{prefix}preempted":N,"{prefix}counters":{…}`.
    pub fn json(&self, prefix: &str, full: bool) -> String {
        let mut out = format!(",\"{prefix}preempted\":{}", self.preempted);

        if full {
            let members: Vec<String> = metric_names()
                .map(|name| (name, self.values(name)))
                .filter(|(_, values)| !values.is_empty())
                .map(|(name, values)| {
                    let values: Vec<String> = values.iter().map(|v| format!("{v:.4}")).collect();
                    format!("\"{name}\":[{}]", values.join(","))
                })
                .collect();
            let _ = write!(out, ",\"{prefix}counters\":{{{}}}", members.join(","));
        }

        out
    }

    /// Medians for the text report, e.g. `allocs 3  bytes 120  peak 96  vcsw 0  syscalls 1`.
    pub fn text(&self) -> String {
        let parts: Vec<String> = metric_names()
            .map(|name| (name, self.values(name)))
            .filter(|(_, values)| !values.is_empty())
            .map(|(name, values)| format!("{name} {:.2}", median(&values)))
            .collect();

        parts.join("  ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readings_are_per_iteration_and_flag_preemption() {
        let meter = Meter {
            full: true,
            overhead: 2,
        };
        let before = Snapshot {
            allocs: 10,
            bytes: 100,
            vcsw: 1,
            invol: 0,
            syscalls: Some(50),
            extra: [0; EXTRA_MAX],
        };
        let after = Snapshot {
            allocs: 50,
            bytes: 900,
            vcsw: 3,
            invol: 1,
            syscalls: Some(62),
            extra: [0; EXTRA_MAX],
        };
        let reading = meter.reading(before, after, 10, 64);
        assert_eq!(
            (reading.allocs, reading.bytes, reading.peak),
            (4.0, 80.0, 64.0)
        );
        assert_eq!((reading.vcsw, reading.syscalls), (0.2, Some(1.0)));
        assert!(reading.preempted);
        assert!(!meter.reading(after, after, 10, 0).preempted);
    }

    #[test]
    fn vram_is_reported_only_when_a_probe_measured_it() {
        let mut series = Series::default();
        series.push(Reading::default());
        assert!(!series.text().contains("vram_sim"));
        series.push(Reading {
            vram: Some(4096.0),
            ..Reading::default()
        });
        assert!(
            series.text().contains("vram_sim 4096.00"),
            "{}",
            series.text()
        );
        assert!(series.json("", true).contains("\"vram_sim\":[4096.0000]"));
    }

    #[test]
    fn series_json_lists_measured_metrics_only() {
        let mut series = Series::default();
        series.push(Reading {
            allocs: 2.0,
            bytes: 16.0,
            peak: 8.0,
            ..Reading::default()
        });
        assert_eq!(series.json("", false), ",\"preempted\":0");
        let json = series.json("old_", true);
        assert!(json.starts_with(",\"old_preempted\":0,\"old_counters\":{\"allocs\":[2.0000]"));
        assert!(!json.contains("syscalls"), "{json}");
        assert!(
            series
                .text()
                .starts_with("allocs 2.00  bytes 16.00  peak 8.00  vcsw 0.00")
        );
    }
}
