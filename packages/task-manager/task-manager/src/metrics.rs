//! Procfs observations owned by the refresh worker. Rates use consecutive
//! observations of the same counters, never a process's lifetime average.
mod process;
mod system;
#[cfg(test)]
mod tests;

use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs, io,
    time::Duration,
};
use stilra_sys::{peercred::effective_uid, time::monotonic_ns};

pub use process::stat_identity;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct Key {
    pub pid: u32,
    pub start_ticks: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Scope {
    Application,
    Background,
    System,
}

#[derive(Clone, Debug)]
pub struct Process {
    pub key: Key,
    pub uid: u32,
    pub name: String,
    pub status: &'static str,
    pub nice: i32,
    pub threads: u32,
    /// Percentage of all CPU capacity, on the same scale as the system card.
    pub cpu: Option<f64>,
    /// Resident bytes.
    pub memory: u64,
    /// Combined read and write bytes per second.
    pub disk: Option<f64>,
    /// Linux exposes network namespace totals, not per-process traffic.
    pub network: Option<f64>,
    pub scope: Scope,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Point {
    pub cpu: Option<f64>,
    pub memory_used: Option<u64>,
    pub memory_total: Option<u64>,
    pub disk: Option<f64>,
    pub network: Option<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub processes: Vec<Process>,
    pub current: Point,
    pub history: Vec<Point>,
    pub uptime_secs: Option<u64>,
}

#[derive(Clone, Copy)]
struct Counters {
    ticks: u64,
    bytes: Option<u64>,
}

#[derive(Default)]
struct Reading {
    at: Duration,
    cpu: Option<system::Cpu>,
    processes: HashMap<Key, Counters>,
    disk: Option<system::Devices>,
    network: Option<system::Devices>,
}

#[derive(Default)]
pub struct Sampler {
    applications: Option<HashSet<String>>,
    previous: Reading,
    history: VecDeque<(Duration, Point)>,
}

impl Sampler {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn sample(&mut self) -> io::Result<Snapshot> {
        let applications = self.applications.get_or_insert_with(process::applications);
        let entries = fs::read_dir("/proc")?;
        let mut reading = Reading {
            at: Duration::from_nanos(monotonic_ns()),
            cpu: system::cpu(),
            disk: system::disk(),
            network: system::network(),
            processes: HashMap::with_capacity(self.previous.processes.len()),
        };
        let elapsed = reading.at.saturating_sub(self.previous.at).as_secs_f64();
        let delta = reading.cpu.and_then(|cpu| cpu.since(self.previous.cpu?));
        let (memory_total, memory_used) = system::memory().unzip();
        let current = Point {
            cpu: delta.and_then(|cpu| percent(cpu.total.checked_sub(cpu.idle)?, cpu.total)),
            memory_total,
            memory_used,
            disk: system::rate(&reading.disk, &self.previous.disk, elapsed),
            network: system::rate(&reading.network, &self.previous.network, elapsed),
        };
        let uid = effective_uid();
        let mut processes = Vec::with_capacity(self.previous.processes.len());
        let mut buffer = Vec::with_capacity(4096);
        for entry in entries.flatten() {
            let Some(pid) = entry
                .file_name()
                .to_str()
                .and_then(|name| name.parse().ok())
            else {
                continue;
            };
            // Exits and hidepid restrictions are expected during enumeration.
            let Some((mut row, counters)) = process::read(pid, uid, applications, &mut buffer)
            else {
                continue;
            };
            self.previous
                .apply(&mut row, counters, delta.map(|cpu| cpu.total), elapsed);
            reading.processes.insert(row.key, counters);
            processes.push(row);
        }
        let history = self.record(reading.at, current);
        self.previous = reading;
        Ok(Snapshot {
            processes,
            current,
            history,
            uptime_secs: system::uptime(),
        })
    }

    fn record(&mut self, now: Duration, current: Point) -> Vec<Point> {
        let cutoff = now.saturating_sub(Duration::from_secs(60));
        while self.history.front().is_some_and(|(at, _)| *at < cutoff) {
            self.history.pop_front();
        }
        // A manual refresh after an action may closely follow a timed poll.
        if self
            .history
            .back()
            .is_some_and(|(at, _)| at.as_secs() == now.as_secs())
        {
            self.history.pop_back();
        }
        self.history.push_back((now, current));
        self.history.iter().map(|(_, point)| *point).collect()
    }
}

impl Reading {
    fn apply(&self, row: &mut Process, counters: Counters, total: Option<u64>, seconds: f64) {
        let Some(previous) = self.processes.get(&row.key) else {
            return;
        };
        row.cpu =
            total.and_then(|ticks| percent(counters.ticks.checked_sub(previous.ticks)?, ticks));
        row.disk = counters.bytes.and_then(|bytes| {
            let delta = bytes.checked_sub(previous.bytes?)?;
            (seconds > 0.0).then(|| delta as f64 / seconds)
        });
    }
}

fn percent(used: u64, total: u64) -> Option<f64> {
    (total > 0).then(|| 100.0 * used.min(total) as f64 / total as f64)
}
