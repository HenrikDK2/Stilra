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

/// Flags the user set, as a bit set; they are never changed.
#[derive(Clone, Copy, Default, Debug)]
pub(super) struct Explicit(u8);

impl Explicit {
    pub(super) const WINDOWS: u8 = 1;
    pub(super) const FIREFOX: u8 = 2;
    pub(super) const FILES: u8 = 4;
    pub(super) const TERMINALS: u8 = 8;
    pub(super) const WORKSPACES: u8 = 16;

    pub(super) fn set(&mut self, flag: u8) {
        self.0 |= flag;
    }

    pub(super) fn has(self, flag: u8) -> bool {
        self.0 & flag != 0
    }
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
    2000 + fillers * 150 + firefox as u64 * 1500 + files as u64 * 300 + terminals as u64 * 100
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
                keep(explicit.has(Explicit::WINDOWS), want.mix.0, step.0),
                keep(explicit.has(Explicit::FIREFOX), want.mix.1, step.1),
                keep(explicit.has(Explicit::FILES), want.mix.2, step.2),
                keep(explicit.has(Explicit::TERMINALS), want.mix.3, step.3),
            ),
            workspaces: keep(explicit.has(Explicit::WORKSPACES), want.workspaces, step.4),
        }
    };
    let fits = |s: Shape| {
        let capped = explicit.has(Explicit::WINDOWS) || s.mix.0 <= window_cap(host);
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
    let capped = if explicit.has(Explicit::WINDOWS) {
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

/// The memory controller's path in a `/proc/self/cgroup` listing, v1 or v2.
pub(super) fn parse_self_cgroup(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let mut parts = line.splitn(3, ':');
        let (_, controllers, path) = (parts.next()?, parts.next()?, parts.next()?);
        (controllers.split(',').any(|c| c == "memory") || controllers.is_empty())
            .then(|| path.to_owned())
    })
}

/// Smallest headroom under the limits of this process's memory cgroup and its parents.
fn own_cgroup_headroom() -> Option<u64> {
    let path = parse_self_cgroup(&fs::read_to_string("/proc/self/cgroup").ok()?)?;
    let mut dir = path.trim_matches('/').to_owned();
    let mut least: Option<u64> = None;
    loop {
        for root in ["/sys/fs/cgroup/memory", "/sys/fs/cgroup"] {
            let read = |f: &str| fs::read_to_string(format!("{root}/{dir}/{f}")).ok();
            let max = read("memory.max").or_else(|| read("memory.limit_in_bytes"));
            let used = read("memory.current").or_else(|| read("memory.usage_in_bytes"));
            if let Some(room) = max.and_then(|m| parse_cgroup(&m, used.as_deref().unwrap_or("0"))) {
                least = Some(least.map_or(room, |l| l.min(room)));
            }
        }
        match dir.rsplit_once('/') {
            Some((parent, _)) => dir = parent.to_owned(),
            None if dir.is_empty() => return least,
            None => dir.clear(),
        }
    }
}

pub(super) fn detect() -> Option<Host> {
    let mem = parse_meminfo(&fs::read_to_string("/proc/meminfo").ok()?)?;
    let cgroup = own_cgroup_headroom();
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
