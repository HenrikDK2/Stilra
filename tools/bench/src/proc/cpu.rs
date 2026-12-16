//! Process CPU in nanoseconds: live threads from `schedstat` (exact), plus the work of exited
//! threads, which only the process-lifetime `stat` ticks keep, at CLK_TCK resolution. Short phases
//! see exact deltas unless a thread exits inside them.

use crate::common::{Result, process};
use std::collections::BTreeMap;
use std::fs;
use std::sync::{Mutex, OnceLock};

fn unsigned(text: &str, field: &str) -> Result<u64> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!("invalid {field}"));
    }
    text.parse().map_err(|_| format!("{field} exceeds u64"))
}

fn stat_ticks(text: &str) -> Result<u64> {
    let (header, _) = text.split_once('(').ok_or("process stat has no command")?;
    let pid = unsigned(header.trim(), "stat PID")?;
    if pid == 0 || u32::try_from(pid).is_err() {
        return Err("invalid stat PID".into());
    }
    let (_, tail) = text
        .rsplit_once(')')
        .ok_or("process stat has no closing command")?;
    let words: Vec<_> = tail.split_whitespace().collect();
    if !matches!(
        words.first().copied(),
        Some("R" | "S" | "D" | "Z" | "T" | "t" | "X" | "x" | "K" | "W" | "P" | "I")
    ) {
        return Err("invalid process stat state".into());
    }
    let counter = |index: usize, name: &str| {
        let word = words
            .get(index)
            .ok_or_else(|| format!("process stat lacks {name}"))?;
        unsigned(word, name)
    };
    counter(11, "utime")?
        .checked_add(counter(12, "stime")?)
        .ok_or_else(|| "process CPU tick total overflow".into())
}

fn parse_hertz(bytes: &[u8]) -> Result<u64> {
    let text = std::str::from_utf8(bytes).map_err(|_| "getconf CLK_TCK is not UTF-8")?;
    let hertz = unsigned(text.trim(), "CLK_TCK")?;
    if hertz == 0 {
        return Err("CLK_TCK must be positive".into());
    }
    Ok(hertz)
}

fn cached_hertz(cache: &OnceLock<u64>, read: impl FnOnce() -> Result<Vec<u8>>) -> Result<u64> {
    if let Some(hertz) = cache.get() {
        return Ok(*hertz);
    }
    let hertz = parse_hertz(&read()?)?;
    Ok(*cache.get_or_init(|| hertz))
}

fn hertz() -> Result<u64> {
    static HERTZ: OnceLock<u64> = OnceLock::new();
    cached_hertz(&HERTZ, || process::stdout("getconf", &["CLK_TCK"]))
}

fn nanoseconds(ticks: u64, hertz: u64) -> Result<u64> {
    let total = u128::from(ticks)
        .checked_mul(1_000_000_000)
        .and_then(|value| value.checked_div(u128::from(hertz)))
        .ok_or("invalid CPU tick conversion")?;
    u64::try_from(total).map_err(|_| "process CPU nanoseconds overflow".into())
}

/// First `schedstat` field: nanoseconds the task has run.
fn schedstat_ns(text: &str) -> Result<u64> {
    unsigned(
        text.split_whitespace().next().unwrap_or(""),
        "schedstat run time",
    )
}

/// Exited threads' share: process ticks beyond the ticks of the threads still alive.
fn combine(live_ns: u64, live_ticks: u64, total_ticks: u64, hertz: u64) -> Result<u64> {
    let exited = nanoseconds(total_ticks.saturating_sub(live_ticks), hertz)?;
    live_ns
        .checked_add(exited)
        .ok_or_else(|| "process CPU nanoseconds overflow".into())
}

/// Process-wide cumulative CPU in nanoseconds; exact for live threads, ticks for exited ones.
pub fn time(pid: u32) -> Result<u64> {
    if pid == 0 {
        return Err("invalid CPU process PID 0".into());
    }
    let hertz = hertz()?;
    let (mut live_ns, mut live_ticks) = (0u64, 0u64);
    let mut exact = false;
    if let Ok(tasks) = fs::read_dir(format!("/proc/{pid}/task")) {
        for task in tasks.flatten() {
            let path = task.path();
            // A thread that exits between listing and reading simply joins the exited share.
            let (Ok(stat), Ok(sched)) = (
                fs::read_to_string(path.join("stat")),
                fs::read_to_string(path.join("schedstat")),
            ) else {
                continue;
            };
            if let (Ok(ticks), Ok(ns)) = (stat_ticks(&stat), schedstat_ns(&sched)) {
                live_ticks += ticks;
                live_ns += ns;
                exact = true;
            }
        }
    }
    let path = format!("/proc/{pid}/stat");
    let text = fs::read_to_string(&path).map_err(|error| format!("{path}: {error}"))?;
    let total = stat_ticks(&text)?;
    let value = if exact {
        combine(live_ns, live_ticks, total, hertz)?
    } else {
        nanoseconds(total, hertz)?
    };
    Ok(monotonic(pid, &text, value))
}

/// A thread exit swaps its exact runtime for floored ticks; never report a drop for one process.
fn monotonic(pid: u32, stat: &str, value: u64) -> u64 {
    static LAST: Mutex<BTreeMap<(u32, String), u64>> = Mutex::new(BTreeMap::new());
    // Field 22 (process start time) tells a reused PID from the same process.
    let started = stat
        .rsplit_once(')')
        .and_then(|(_, tail)| tail.split_whitespace().nth(19))
        .unwrap_or_default()
        .to_owned();
    let Ok(mut last) = LAST.lock() else {
        return value;
    };
    let seen = last.entry((pid, started)).or_insert(value);
    *seen = (*seen).max(value);
    *seen
}

/// Report the actual conversion basis; do not imply scheduler-runtime precision.
pub fn basis() -> String {
    match hertz() {
        Ok(hertz) => format!(
            "WM CPU is live-thread `schedstat` nanoseconds plus exited-thread `/proc/<pid>/stat` utime + stime ticks ({hertz} ticks/s, {:.3} ms per tick; only exited threads are quantized). Compare captures with the same CPU accounting.",
            1000.0 / hertz as f64
        ),
        Err(error) => format!(
            "WM CPU basis: `/proc/<pid>/stat` utime + stime; tick resolution unavailable ({error})."
        ),
    }
}

#[cfg(test)]
mod tests;
