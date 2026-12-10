//! Memory counters, resource samples, frame rows and capture files of a corpus [`Trace`]
//! (rest of `scripts/profile/corpus.py`), plus the scratch directory a case writes into.

use super::corpus::{MS, PID, REFRESH_NS, T0, Trace, stamp};
use crate::json::{Style, Value, dumps};
use crate::{list, obj};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// One `samples.jsonl` process row.
pub(super) fn process_row(name: &str, pid: i64, utime: i64, pss_kib: i64) -> Value {
    obj! {
        "pid" => pid,
        "started" => 9,
        "name" => name,
        "utime" => utime,
        "stime" => 0,
        "pss_kib" => pss_kib,
        "uss_kib" => 1,
        "rss_kib" => 1,
        "fds" => 3,
        "threads" => list![],
        "gpu_engine_ns" => obj! {},
    }
}

/// One `samples.jsonl` line at `mono_ns`.
pub(super) fn sample(mono_ns: i64, processes: Vec<Value>) -> Value {
    obj! {
        "mono_ns" => mono_ns,
        "system" => obj! { "psi" => obj! {}, "cpu_freq_khz" => Value::Null, "load" => Value::Null },
        "processes" => processes,
    }
}

/// `frame_rows` arguments: presented frames of one output.
pub(super) struct Rows<'a> {
    pub rate: i64,
    pub surface: i64,
    pub app: &'a str,
    pub pid: i64,
    /// Keep the surface commit identical across frames.
    pub same: bool,
}

impl Trace {
    pub fn memory(&mut self, source: &str, surface: i64, value: i64, at: i64) {
        self.events.push(obj! {
            "name" => format!("memory:{source}"),
            "ph" => "C",
            "ts" => stamp(at),
            "pid" => PID,
            "tid" => 0,
            "args" => obj! { "id" => surface, "value" => value, "width" => 5120, "height" => 1440 },
        });
    }

    /// Python `grow(name, pid, start_mib, end_mib)` with `step_s=2`.
    pub fn grow(&mut self, name: &str, pid: i64, start_mib: i64, end_mib: i64) {
        let step_s = 2;
        let count = self.seconds / step_s + 1;

        for index in 0..count {
            let mib =
                start_mib as f64 + ((end_mib - start_mib) * index) as f64 / (count - 1) as f64;
            let row = process_row(name, pid, 100 * index, (mib * 1024.0) as i64);
            self.samples
                .push(sample(T0 + index * step_s * 1_000_000_000, vec![row]));
        }
    }

    pub fn frame_rows(&mut self, rows: &Rows) {
        let step = 1_000_000_000 / rows.rate;

        for frame in 0..self.seconds * rows.rate {
            let at = T0 + frame * step;
            let commit = if rows.same { 1 } else { frame + 1 };
            let surface = obj! {
                "surface_id" => rows.surface,
                "app_id" => rows.app,
                "owner_pid" => rows.pid,
                "commit_sequence" => commit,
                "commit_received_ns" => at - 2 * MS,
                "commit_applied_ns" => at - MS,
                "commit_to_photon_ns" => 3 * MS,
            };

            self.frames.push(obj! {
                "output" => "DP-1",
                "frame" => frame,
                "frame_ns" => at,
                "presented_ns" => at + MS,
                "duration_ns" => 300_000,
                "refresh_ns" => REFRESH_NS,
                "stages_ns" => obj! { "compose" => 300_000 },
                "miss_reason" => Value::Null,
                "surfaces" => list![surface],
            });
        }
    }

    /// The files `stilra-profile report` reads.
    pub fn write(&self, directory: &Path) -> io::Result<()> {
        fs::create_dir_all(directory)?;
        let trace = obj! {
            "processId" => PID,
            "processStartTicks" => 5000,
            "droppedEvents" => 0,
            "overwrittenEvents" => self.overwritten,
            "profile" => obj! {},
            "traceEvents" => self.events.clone(),
        };

        let capture = obj! {
            "clock_ticks" => 100,
            "wayland_display" => "wayland-0",
            "os_release" => "eval",
            "duration_ns" => self.seconds * 1_000_000_000,
            "start_mono_ns" => T0,
            "collector_cpu_percent" => self.collector_cpu,
        };

        let output = obj! {
            "name" => "DP-1",
            "width" => 5120,
            "height" => 1440,
            "refresh_mhz" => 120_000,
            "scale" => 1,
        };

        let session = obj! { "outputs" => list![output] };
        fs::write(
            directory.join("wm.trace.json"),
            dumps(&trace, Style::Spaced),
        )?;
        fs::write(
            directory.join("capture.json"),
            dumps(&capture, Style::Spaced),
        )?;
        fs::write(
            directory.join("session.json"),
            dumps(&session, Style::Spaced),
        )?;
        fs::write(directory.join("frames.jsonl"), lines(&self.frames))?;

        fs::write(directory.join("samples.jsonl"), lines(&self.samples))
    }
}

fn lines(rows: &[Value]) -> String {
    rows.iter()
        .map(|row| dumps(row, Style::Spaced) + "\n")
        .collect()
}

/// A fresh directory under the system temp dir, removed on drop.
pub(super) struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new() -> io::Result<Self> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("stilra-profile-eval-{}-{serial}", std::process::id());
        let path = std::env::temp_dir().join(name);
        // A stale directory of an earlier process with the same pid.
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path)?;

        Ok(Self(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
