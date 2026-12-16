//! Read the compositor's AMD DRM device state during profile capture.

use crate::json::{self, Style, Value};
use crate::obj;
use crate::proc::read::{PROC, entries, name_of, number, read};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub const INTERVAL_NS: i64 = 100_000_000;

/// amdgpu devices behind the DRM nodes `pid` holds open, sorted.
fn devices(pid: i64) -> Vec<PathBuf> {
    let mut nodes = Vec::new();

    for fd in entries(&Path::new(PROC).join(pid.to_string()).join("fd")) {
        let Ok(target) = fs::read_link(&fd) else {
            continue;
        };

        // perf-ok: small fixed list
        if target.parent() == Some(Path::new("/dev/dri")) && !nodes.contains(&name_of(&target)) {
            nodes.push(name_of(&target));
        }
    }

    let mut result: Vec<PathBuf> = Vec::new();

    for node in nodes {
        let Ok(path) = fs::canonicalize(Path::new("/sys/class/drm").join(node).join("device"))
        else {
            continue;
        };
        let amdgpu =
            fs::canonicalize(path.join("driver")).is_ok_and(|driver| name_of(&driver) == "amdgpu");

        // perf-ok: small fixed list
        if path.join("gpu_busy_percent").is_file() && amdgpu && !result.contains(&path) {
            result.push(path);
        }
    }

    result.sort_unstable();

    result
}

/// `(level, MHz)` of the active (`*`) line of a `pp_dpm_*` table.
fn clock(path: &Path) -> (Option<i64>, Option<i64>) {
    for line in read(path).lines() {
        if line.ends_with('*') {
            let words: Vec<&str> = line.split_whitespace().collect();
            let level = words
                .first()
                .and_then(|word| number(word.trim_end_matches(':')));
            let mhz = words.get(1).and_then(|word| {
                let lower = word.to_lowercase();
                number(lower.strip_suffix("mhz").unwrap_or(&lower))
            });
            return (level, mhz);
        }
    }

    (None, None)
}

/// The first `hwmon/hwmon*/temp1_input` of a device.
fn temperature(device: &Path) -> Option<PathBuf> {
    entries(&device.join("hwmon"))
        .into_iter()
        .filter(|path| name_of(path).starts_with("hwmon"))
        .map(|path| path.join("temp1_input"))
        .find(|path| fs::symlink_metadata(path).is_ok())
}

pub struct GpuState {
    pub targets: Vec<(PathBuf, Option<PathBuf>)>,
}

impl GpuState {
    pub fn new(pid: i64) -> Self {
        let targets = devices(pid)
            .into_iter()
            .map(|path| {
                let sensor = temperature(&path);
                (path, sensor)
            })
            .collect();

        Self { targets }
    }

    pub fn sample(&self) -> Vec<Value> {
        self.targets
            .iter()
            .map(|(path, temperature)| {
                let (core_level, core_mhz) = clock(&path.join("pp_dpm_sclk"));
                let (memory_level, memory_mhz) = clock(&path.join("pp_dpm_mclk"));
                let mode = read(&path.join("power_dpm_force_performance_level"));
                let mode = mode.trim();

                obj! {
                    "device" => name_of(path),
                    "mono_ns" => stilra_sys::time::monotonic_ns(),
                    "busy_percent" => number(&read(&path.join("gpu_busy_percent"))),
                    "core_mhz" => core_mhz,
                    "core_level" => core_level,
                    "memory_mhz" => memory_mhz,
                    "memory_level" => memory_level,
                    "power_mode" => (!mode.is_empty()).then_some(mode),
                    "temperature_mc" => temperature.as_ref().and_then(|path| number(&read(path))),
                }
            })
            .collect()
    }

    pub fn write(&self, stream: &mut impl Write) -> io::Result<()> {
        for snapshot in self.sample() {
            let mut line = json::dumps(&snapshot, Style::Compact);
            line.push('\n');
            stream.write_all(line.as_bytes())?;
        }

        Ok(())
    }
}
