//! Small shared helpers for the ops tools: clock, CPUs, timings log, logs directory.

use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// `CARGO_TARGET_DIR` or `.target`, as the Python tools resolved it (relative to the cwd).
pub fn target_dir() -> PathBuf {
    match std::env::var("CARGO_TARGET_DIR") {
        Ok(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => PathBuf::from(".target"),
    }
}

/// Parse a kernel CPU list such as `0,8` or `4-7,12-15`.
pub fn parse_cpu_list(text: &str) -> Vec<usize> {
    let mut cpus = Vec::new();

    for part in text.trim().split(',') {
        let (low, high) = part.split_once('-').unwrap_or((part, part));

        if let (Ok(low), Ok(high)) = (low.parse::<usize>(), high.parse::<usize>()) {
            cpus.extend(low..=high);
        }
    }

    cpus.sort_unstable();
    cpus.dedup();

    cpus
}

pub fn format_cpu_list(cpus: &[usize]) -> String {
    let mut sorted = cpus.to_vec();
    sorted.sort_unstable();

    sorted
        .iter()
        .map(usize::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

/// CPUs this process may run on (`Cpus_allowed_list` of /proc/self/status).
pub fn allowed_cpus() -> Vec<usize> {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let list = status
        .lines()
        .find_map(|line| line.strip_prefix("Cpus_allowed_list:"));

    match list {
        Some(list) => parse_cpu_list(list),
        None => (0..std::thread::available_parallelism().map_or(1, |n| n.get())).collect(),
    }
}

pub fn uid() -> u32 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();

    status
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))
        .and_then(|rest| rest.split_whitespace().next()?.parse().ok())
        .unwrap_or(0)
}

/// Append `ts name seconds exit` to `<target>/logs/timings.tsv`; never fails the caller.
pub fn record_timing(name: &str, seconds: f64, code: i32) {
    let path = target_dir().join("logs").join("timings.tsv");
    let _ = std::fs::create_dir_all(path.parent().unwrap_or(&PathBuf::from(".")));

    if let Ok(mut out) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(out, "{}\t{name}\t{seconds:.1}\t{code}", now());
    }
}

pub fn logs_dir() -> PathBuf {
    let dir = target_dir().join("logs");
    let _ = std::fs::create_dir_all(&dir);

    dir
}
