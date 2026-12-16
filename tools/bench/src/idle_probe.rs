//! Profiler-free wm probes shared by the idle benchmarks: `/proc/PID/stat` CPU and faults,
//! per-thread context switches (the leader's voluntary switches are a proxy, not event-loop turns),
//! `smaps_rollup` and per-class `smaps` PSS.

use crate::common::{Result, process};
use std::collections::BTreeMap;
use std::fs;
use std::sync::OnceLock;
use std::time::Instant;

/// Fields after the closing ")" of /proc/PID/stat.
const MINFLT: usize = 7;
const UTIME: usize = 11;
const STIME: usize = 12;

/// Seconds of CLOCK_MONOTONIC: the clock of the wm's trace stamps. std keeps `Instant` opaque,
/// but its debug text carries the timespec.
pub fn monotonic_s() -> f64 {
    let text = format!("{:?}", Instant::now());
    let field = |name: &str| -> f64 {
        text.split(name)
            .nth(1)
            .and_then(|rest| {
                rest.trim_start_matches(": ")
                    .split(|c: char| !c.is_ascii_digit())
                    .next()
            })
            .and_then(|digits| digits.parse().ok())
            .unwrap_or(f64::NAN)
    };

    field("tv_sec") + field("tv_nsec") / 1e9
}

pub fn ticks() -> Result<f64> {
    static HERTZ: OnceLock<f64> = OnceLock::new();

    if let Some(hertz) = HERTZ.get() {
        return Ok(*hertz);
    }

    let out = process::stdout("getconf", &["CLK_TCK"])?;
    let hertz: f64 = String::from_utf8_lossy(&out)
        .trim()
        .parse()
        .map_err(|e| format!("CLK_TCK: {e}"))?;

    Ok(*HERTZ.get_or_init(|| hertz))
}

/// Integer `key: value [unit]` lines of a procfs file.
pub fn fields(path: &str) -> Result<BTreeMap<String, i64>> {
    let text = fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;

    Ok(text
        .lines()
        .filter_map(|line| {
            let (key, rest) = line.split_once(':')?;
            let first = rest.split_whitespace().next()?;

            first.parse().ok().map(|value| (key.to_owned(), value))
        })
        .collect())
}

/// Cumulative CPU seconds, faults and switches of one process at one instant.
#[derive(Clone, Copy)]
pub struct Counters {
    pub at: f64,
    pub utime: f64,
    pub stime: f64,
    pub minflt: f64,
    pub wakes: f64,
    /// Voluntary context switches of the main thread; one per blocking wait, not per loop turn.
    pub ctxt: f64,
}

pub fn counters(pid: u32) -> Result<Counters> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).map_err(|e| e.to_string())?;
    let words: Vec<&str> = stat
        .rsplit_once(')')
        .ok_or("bad stat")?
        .1
        .split_whitespace()
        .collect();
    let number = |at: usize| -> f64 { words.get(at).and_then(|w| w.parse().ok()).unwrap_or(0.0) };
    let mut switches = 0;

    for task in fs::read_dir(format!("/proc/{pid}/task"))
        .map_err(|e| e.to_string())?
        .flatten()
    {
        // A thread can exit between listing and reading.
        let Ok(status) = fields(&format!("{}/status", task.path().display())) else {
            continue;
        };

        switches += status.get("voluntary_ctxt_switches").unwrap_or(&0)
            + status.get("nonvoluntary_ctxt_switches").unwrap_or(&0);
    }

    let leader = fields(&format!("/proc/{pid}/status"))?;
    let hertz = ticks()?;

    Ok(Counters {
        at: monotonic_s(),
        utime: number(UTIME) / hertz,
        stime: number(STIME) / hertz,
        minflt: number(MINFLT),
        wakes: switches as f64,
        ctxt: *leader.get("voluntary_ctxt_switches").unwrap_or(&0) as f64,
    })
}

/// Per-window rates between two samples.
pub fn rates(before: &Counters, after: &Counters) -> BTreeMap<String, f64> {
    let elapsed = after.at - before.at;
    let mut out = BTreeMap::new();
    let mut put = |key: &str, value: f64| out.insert(key.to_owned(), value);
    put("seconds", elapsed);
    put("utime", 100.0 * (after.utime - before.utime) / elapsed);
    put("stime", 100.0 * (after.stime - before.stime) / elapsed);
    put(
        "cpu",
        100.0 * (after.utime - before.utime + after.stime - before.stime) / elapsed,
    );
    put("minflt", after.minflt - before.minflt);
    put("faults_s", (after.minflt - before.minflt) / elapsed);
    put("wakes_s", (after.wakes - before.wakes) / elapsed);
    put("ctxt", after.ctxt - before.ctxt);
    put("ctxt_s", (after.ctxt - before.ctxt) / elapsed);

    out
}

type Matcher = fn(&str) -> bool;

fn classes_table() -> [(&'static str, Matcher); 7] {
    [
        ("pixels", |n| n == "[anon:stilra:pixels]"),
        ("vk-host-import", |n| n == "[anon:stilra:vk-host-import]"),
        ("memfd/shm", |n| {
            n.starts_with("/memfd:") || n.starts_with("/dev/shm/") || n.starts_with("/SYSV")
        }),
        ("gpu", |n| n.starts_with("/dev/dri") || n.contains("amdgpu")),
        ("heap/anon", |n| {
            n == "[heap]" || n == "[anon]" || n.starts_with("[anon:")
        }),
        ("driver-libs", |n| {
            ["vulkan", "mesa", "lvp", "LLVM", "radv"]
                .iter()
                .any(|k| n.contains(k))
        }),
        ("files", |n| n.starts_with('/')),
    ]
}

/// PSS MiB per mapping class, plus `rss` and total `pss`. `pixels` and `vk-host-import` are
/// absent when the kernel keeps no anon VMA names (the wm's `stilra:*` labels never reach smaps).
pub fn classes(pid: u32) -> Result<BTreeMap<String, f64>> {
    let table = classes_table();
    let mut totals: BTreeMap<&str, i64> = table.iter().map(|(name, _)| (*name, 0)).collect();
    totals.insert("other", 0);
    let text = fs::read_to_string(format!("/proc/{pid}/smaps")).map_err(|e| e.to_string())?;
    let mut name: Option<String> = None;
    let mut named = false;

    for line in text.lines() {
        let (head, rest) = line.split_once(' ').unwrap_or((line, ""));

        if head.contains('-') && !head.contains(':') {
            let parts: Vec<&str> = rest.split_whitespace().collect();

            let mapped = if parts.len() >= 5 {
                parts[4..].join(" ")
            } else {
                "[anon]".to_owned()
            };
            let mapped = mapped
                .strip_suffix(" (deleted)")
                .unwrap_or(&mapped)
                .to_owned();
            named |= mapped.starts_with("[anon:stilra:");
            name = Some(mapped);
        } else if head == "Pss:"
            && let Some(mapping) = &name
        {
            let kind = table
                .iter()
                .find(|(_, matches)| matches(mapping))
                .map_or("other", |(kind, _)| kind);
            *totals.entry(kind).or_default() += rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<i64>().ok())
                .unwrap_or(0);
        }
    }

    let status = fields(&format!("/proc/{pid}/status"))?;
    let rollup = fields(&format!("/proc/{pid}/smaps_rollup"))?;
    let mut out: BTreeMap<String, f64> = totals
        .into_iter()
        .map(|(k, kib)| (k.to_owned(), kib as f64 / 1024.0))
        .collect();

    if !named {
        out.remove("pixels");
        out.remove("vk-host-import");
    }

    out.insert(
        "rss".into(),
        *status.get("VmRSS").unwrap_or(&0) as f64 / 1024.0,
    );
    out.insert(
        "pss".into(),
        *rollup.get("Pss").unwrap_or(&0) as f64 / 1024.0,
    );

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monotonic_clock_parses_and_advances() {
        let first = monotonic_s();
        std::thread::sleep(std::time::Duration::from_millis(5));

        assert!(first > 0.0 && monotonic_s() > first);
    }

    #[test]
    fn own_process_counters_read() {
        let pid = std::process::id();
        let a = counters(pid).unwrap();
        let b = counters(pid).unwrap();

        assert!(rates(&a, &b)["seconds"] >= 0.0);
        assert!(classes(pid).unwrap()["rss"] > 0.0);
    }
}
