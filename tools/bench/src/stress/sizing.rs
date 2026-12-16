//! Fit the mixed workload to the host: the default mix OOM-killed small cloud hosts, so scale
//! the dimensions the user left alone down a ladder until the estimate fits available memory.

use crate::stress_load::Mix;
use std::fs;

#[cfg(test)]
mod tests;

/// What the host can give a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Host {
    pub(super) avail_mib: u64,
    pub(super) cpus: usize,
    /// Where the limit came from, for the message.
    pub(super) source: &'static str,
}

/// Flags the user set; they are never changed.
#[derive(Clone, Copy, Default, Debug)]
pub(super) struct Explicit {
    pub(super) windows: bool,
    pub(super) firefox: bool,
    pub(super) files: bool,
    pub(super) terminals: bool,
    pub(super) workspaces: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Shape {
    pub(super) mix: (usize, usize, usize, usize),
    pub(super) workspaces: usize,
}

impl Shape {
    pub(super) fn of(mix: &Mix, workspaces: usize) -> Self {
        Self {
            mix: (mix.windows, mix.firefox, mix.files, mix.terminals),
            workspaces,
        }
    }
}

/// Steps from the full mix down to the `--quick` mix: (windows, firefox, files, terminals, workspaces).
const LADDER: &[(usize, usize, usize, usize, usize)] = &[
    (100, 3, 4, 6, 5),
    (100, 1, 4, 6, 5),
    (60, 1, 2, 4, 3),
    (40, 0, 2, 3, 3),
    (16, 0, 1, 2, 2),
];

/// Estimated resident MiB of the session plus each client kind.
pub(super) fn cost_mib(mix: (usize, usize, usize, usize)) -> u64 {
    let (windows, firefox, files, terminals) = mix;
    let fillers = windows.saturating_sub(firefox + files + terminals) as u64;
    1500 + fillers * 40 + firefox as u64 * 1000 + files as u64 * 200 + terminals as u64 * 80
}

/// Keep a quarter of available memory free for the kernel, perf and page cache.
fn budget_mib(host: Host) -> u64 {
    host.avail_mib / 4 * 3
}

/// Windows one CPU can drive; below four CPUs the compositor starves before memory runs out.
fn window_cap(host: Host) -> usize {
    if host.cpus >= 4 {
        usize::MAX
    } else {
        host.cpus.max(1) * 30
    }
}

/// The shape to run and why it differs from the request, if it does.
pub(super) fn fit(want: Shape, explicit: Explicit, host: Host) -> (Shape, Option<String>) {
    let pick = |step: &(usize, usize, usize, usize, usize)| {
        let keep =
            |set: bool, asked: usize, ladder: usize| if set { asked } else { asked.min(ladder) };
        Shape {
            mix: (
                keep(explicit.windows, want.mix.0, step.0),
                keep(explicit.firefox, want.mix.1, step.1),
                keep(explicit.files, want.mix.2, step.2),
                keep(explicit.terminals, want.mix.3, step.3),
            ),
            workspaces: keep(explicit.workspaces, want.workspaces, step.4),
        }
    };
    let fits = |s: Shape| {
        let capped = explicit.windows || s.mix.0 <= window_cap(host);
        cost_mib(s.mix) <= budget_mib(host) && capped
    };
    if fits(want) {
        return (want, None);
    }
    let chosen = LADDER
        .iter()
        .map(pick)
        .find(|s| fits(*s))
        .unwrap_or_else(|| pick(&LADDER[LADDER.len() - 1]));
    let capped = if explicit.windows {
        chosen
    } else {
        cap_windows(chosen, host)
    };
    if capped == want {
        return (want, None);
    }
    let why = if cost_mib(want.mix) > budget_mib(host) {
        format!(
            "the requested mix needs about {} MiB but {} MiB is available ({}, {} CPUs)",
            cost_mib(want.mix),
            host.avail_mib,
            host.source,
            host.cpus
        )
    } else {
        format!("only {} CPUs ({} MiB available)", host.cpus, host.avail_mib)
    };
    let note = format!(
        "bench-stress: auto-sized to {} windows ({} firefox, {} files, {} terminals) on {} workspaces: {why}; pass the flags explicitly or --no-fit to override",
        capped.mix.0, capped.mix.1, capped.mix.2, capped.mix.3, capped.workspaces
    );
    (capped, Some(note))
}

fn cap_windows(mut shape: Shape, host: Host) -> Shape {
    let apps = shape.mix.1 + shape.mix.2 + shape.mix.3;
    shape.mix.0 = shape.mix.0.min(window_cap(host).max(apps));
    shape
}

/// Count the CPUs in a kernel list such as `0-3,6`.
pub(super) fn parse_cpu_list(list: &str) -> Option<usize> {
    let mut total = 0;
    for part in list.trim().split(',') {
        let (lo, hi) = part.split_once('-').unwrap_or((part, part));
        total += hi
            .parse::<usize>()
            .ok()?
            .checked_sub(lo.parse::<usize>().ok()?)?
            + 1;
    }
    Some(total)
}

pub(super) fn parse_meminfo(text: &str) -> Option<u64> {
    let line = text.lines().find(|l| l.starts_with("MemAvailable:"))?;
    let kib: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kib / 1024)
}

/// Headroom under a cgroup limit in MiB; `max` text and current usage in bytes.
pub(super) fn parse_cgroup(max: &str, current: &str) -> Option<u64> {
    let max: u64 = max.trim().parse().ok()?;
    let used: u64 = current.trim().parse().unwrap_or(0);
    Some(max.saturating_sub(used) / (1 << 20))
}

pub(super) fn detect() -> Option<Host> {
    let mem = parse_meminfo(&fs::read_to_string("/proc/meminfo").ok()?)?;
    let cgroup = ["/sys/fs/cgroup", "/sys/fs/cgroup/memory"]
        .iter()
        .find_map(|dir| {
            let read = |f: &str| fs::read_to_string(format!("{dir}/{f}")).ok();
            let max = read("memory.max").or_else(|| read("memory.limit_in_bytes"))?;
            let used = read("memory.current")
                .or_else(|| read("memory.usage_in_bytes"))
                .unwrap_or_default();
            parse_cgroup(&max, &used)
        });
    // The harness pins bench-stress to one CPU inside a sandbox, so take the most any source shows.
    let online = fs::read_to_string("/sys/devices/system/cpu/online")
        .ok()
        .and_then(|list| parse_cpu_list(&list));
    let listed = fs::read_to_string("/proc/cpuinfo")
        .ok()
        .map(|text| text.lines().filter(|l| l.starts_with("processor")).count());
    let pinned = std::thread::available_parallelism().map_or(1, |n| n.get());
    let cpus = [online.unwrap_or(0), listed.unwrap_or(0), pinned]
        .into_iter()
        .max()
        .unwrap_or(1);
    Some(match cgroup {
        Some(limit) if limit < mem => Host {
            avail_mib: limit,
            cpus,
            source: "cgroup memory.max",
        },
        _ => Host {
            avail_mib: mem,
            cpus,
            source: "MemAvailable",
        },
    })
}
