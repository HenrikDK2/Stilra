//! Procfs counters of a compositor process: CPU time and one memory/switch sample.

use crate::common::Result;
use std::fs;

pub mod checkpoint;
mod cpu;

pub use cpu::{basis as cpu_basis, time as process_cpu_time};

/// High-resolution scheduler runtime summed over currently live threads.
/// Thread exits can remove accumulated work; stress phases use `process_cpu_time` instead.
pub fn cpu_time(pid: u32) -> Result<u64> {
    let tasks = fs::read_dir(format!("/proc/{pid}/task")).map_err(|e| format!("task list: {e}"))?;
    let mut total = 0;

    for task in tasks.flatten() {
        // This live-thread snapshot omits threads that exit before their counter is read.
        let Ok(text) = fs::read_to_string(task.path().join("schedstat")) else {
            continue;
        };

        total += text
            .split_whitespace()
            .next()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
    }

    Ok(total)
}

/// Memory and context-switch counters of one process.
pub struct Sample {
    pub pss_kib: i64,
    pub rss_kib: i64,
    pub voluntary: i64,
}

fn field(text: &str, key: &str) -> Option<i64> {
    text.lines()
        .find_map(|line| line.strip_prefix(key)?.strip_prefix(':'))
        .and_then(|rest| rest.split_whitespace().next()?.parse().ok())
}

/// Voluntary context switches summed over all live threads, a wakeup count.
pub fn voluntary_switches(pid: u32) -> Result<i64> {
    let tasks = fs::read_dir(format!("/proc/{pid}/task")).map_err(|e| e.to_string())?;
    let mut voluntary = 0;

    for task in tasks.flatten() {
        let Ok(status) = fs::read_to_string(task.path().join("status")) else {
            continue;
        };

        voluntary += field(&status, "voluntary_ctxt_switches").unwrap_or(0);
    }

    Ok(voluntary)
}

/// PSS from `smaps_rollup` and voluntary switches summed over all threads.
pub fn sample(pid: u32) -> Result<Sample> {
    let rollup =
        fs::read_to_string(format!("/proc/{pid}/smaps_rollup")).map_err(|e| e.to_string())?;

    Ok(Sample {
        pss_kib: field(&rollup, "Pss").ok_or("smaps_rollup has no Pss")?,
        rss_kib: field(&rollup, "Rss").ok_or("smaps_rollup has no Rss")?,
        voluntary: voluntary_switches(pid)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_reads_kib_lines() {
        assert_eq!(field("Rss:   12 kB\nPss:   7 kB\n", "Pss"), Some(7));
        let status = "nonvoluntary_ctxt_switches:\t3\nvoluntary_ctxt_switches:\t5\n";
        assert_eq!(field(status, "voluntary_ctxt_switches"), Some(5));
    }

    #[test]
    fn own_process_has_counters() {
        let pid = std::process::id();
        assert!(cpu_time(pid).is_ok());
        assert!(sample(pid).unwrap().pss_kib > 0);
    }
}
