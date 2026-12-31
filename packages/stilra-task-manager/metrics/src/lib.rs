//! Procfs observations owned by the refresh worker. Rates use consecutive
//! observations of the same counters, never a process's lifetime average.
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod details;
pub mod gpu;
pub mod identity;
pub mod process;
pub mod system;
#[cfg(test)]
mod tests;

use std::{
    collections::{HashMap, VecDeque},
    fs, io,
    sync::Arc,
    time::Duration,
};
use stilra_sys::{peercred::effective_uid, time::monotonic_ns};

pub use task_core::{Key, stat_identity};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Scope {
    Application,
    Background,
    System,
}

#[derive(Clone, Debug)]
pub struct Process {
    pub parent_pid: u32,
    pub key: Key,
    pub uid: u32,
    pub kernel: bool,
    /// Sanitized kernel comm, retained for protection checks and search.
    pub name: String,
    pub identity: Option<Arc<identity::Identity>>,
    pub packaged_component: bool,
    pub leader_state: char,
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
pub struct DetailPoint {
    pub at: Duration,
    pub summary: Point,
    pub cpu_user: Option<f64>,
    pub cpu_system: Option<f64>,
    pub cpu_iowait: Option<f64>,
    pub cpu_steal: Option<f64>,
    pub load_1: Option<f64>,
    pub load_5: Option<f64>,
    pub load_15: Option<f64>,
    pub context_switches: Option<f64>,
    pub interrupts: Option<f64>,
    pub memory_cached: Option<u64>,
    pub memory_pressure: Option<f64>,
    pub devices: details::Details,
    pub gpus: Vec<gpu::GpuSample>,
    /// Sorted by Linux logical CPU id. A new CPU has no rate yet.
    pub cores: Vec<(u32, Option<f64>)>,
    pub swap_used: Option<u64>,
    pub swap_total: Option<u64>,
    pub disk_read: Option<f64>,
    pub disk_write: Option<f64>,
    pub network_receive: Option<f64>,
    pub network_send: Option<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct Detail {
    pub current: Arc<DetailPoint>,
    /// Up to fifteen minutes of shared samples, oldest first.
    pub history: Vec<Arc<DetailPoint>>,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub detail: Detail,
    pub processes: Vec<Process>,
    pub icons: Arc<HashMap<String, String>>,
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
    cpu: system::Cpus,
    processes: HashMap<Key, Counters>,
}

#[derive(Default)]
pub struct Sampler {
    applications: Option<identity::Catalog>,
    previous: Reading,
    scratch: Reading,
    stat_buf: Vec<u8>,
    proc_buf: Vec<u8>,
    history: VecDeque<Arc<DetailPoint>>,
    devices: details::Sampler,
    probes: details::probes::Sampler,
}

impl Sampler {
    pub fn new() -> Self {
        Self::default()
    }

    // The sample lane runs on a detached thread. Keep this guard on the
    // runtime thread so an in-flight child is reaped before process exit.
    pub fn shutdown_guard(&self) -> impl Drop + use<> {
        self.probes.shutdown_guard()
    }

    pub fn sample(&mut self) -> io::Result<Snapshot> {
        let _stall = stilra_log::StallGuard::start("task-metrics", "sample", 250);
        let applications = self
            .applications
            .get_or_insert_with(identity::Catalog::installed);
        let icons = Arc::clone(&applications.icons);
        let entries = fs::read_dir("/proc")?;
        let mut reading = std::mem::take(&mut self.scratch);
        reading.at = Duration::from_nanos(monotonic_ns());
        system::cpu_into(&mut self.stat_buf, &mut reading.cpu);
        reading.processes.clear();
        let elapsed = reading.at.saturating_sub(self.previous.at).as_secs_f64();
        let delta = reading
            .cpu
            .aggregate
            .and_then(|cpu| cpu.since(self.previous.cpu.aggregate?));
        let mut devices = self.devices.sample(elapsed);
        let (hardware, gpus) = self.probes.sample(reading.at);
        devices.hardware = hardware;
        let details = reading.details(&self.previous.cpu, delta, elapsed, devices, gpus);
        let current = details.summary;
        let uid = effective_uid();
        let mut processes = Vec::with_capacity(self.previous.processes.len());
        if self.proc_buf.capacity() < 4096 {
            self.proc_buf.reserve(4096);
        }
        for entry in entries.flatten() {
            let Some(pid) = entry
                .file_name()
                .to_str()
                .and_then(|name| name.parse().ok())
            else {
                continue;
            };

            // Exits and hidepid restrictions are expected during enumeration.
            let Some((mut row, counters)) =
                process::read(pid, uid, applications, &mut self.proc_buf)
            else {
                continue;
            };
            self.previous
                .apply(&mut row, counters, delta.map(|cpu| cpu.total), elapsed);
            reading.processes.insert(row.key, counters);
            processes.push(row);
        }
        let (history, detail) = self.record(details);
        self.scratch = std::mem::replace(&mut self.previous, reading);
        Ok(Snapshot {
            processes,
            icons,
            current,
            history,
            detail,
            uptime_secs: system::uptime(),
        })
    }

    fn record(&mut self, detail: DetailPoint) -> (Vec<Point>, Detail) {
        let now = detail.at;
        let cutoff = now.saturating_sub(Duration::from_secs(900));
        while self
            .history
            .front()
            .is_some_and(|sample| sample.at < cutoff)
        {
            self.history.pop_front();
        }
        // Keep at most one sample per two-second refresh interval even if
        // controls trigger extra reads. Never synthesize data during a pause.
        if self
            .history
            .back()
            .is_some_and(|sample| sample.at.as_secs() / 2 == now.as_secs() / 2)
        {
            self.history.pop_back();
        }
        let current = Arc::new(detail);
        self.history.push_back(Arc::clone(&current));
        let cutoff = now.saturating_sub(Duration::from_secs(60));
        let points = self
            .history
            .iter()
            .filter(|sample| sample.at >= cutoff)
            .map(|sample| sample.summary)
            .collect();
        let history = self.history.iter().cloned().collect();
        (points, Detail { current, history })
    }
}

impl Reading {
    fn details(
        &self,
        before: &system::Cpus,
        delta: Option<system::Cpu>,
        elapsed: f64,
        devices: details::Details,
        gpus: Vec<gpu::GpuSample>,
    ) -> DetailPoint {
        let memory = system::memory();
        let (memory_total, memory_used) = memory.ram.unzip();
        let (swap_total, swap_used) = memory.swap.unzip();
        let load = system::load();
        let rate = |now: Option<u64>, old: Option<u64>| {
            let count = now?.checked_sub(old?)?;
            (elapsed > 0.0).then_some(count as f64 / elapsed)
        };
        let summary = Point {
            cpu: delta.and_then(system::Cpu::usage),
            memory_total,
            memory_used,
            disk: devices
                .disk
                .read
                .zip(devices.disk.write)
                .map(|(read, write)| read + write),
            network: devices
                .network
                .receive
                .zip(devices.network.send)
                .map(|(rx, tx)| rx + tx),
        };
        DetailPoint {
            at: self.at,
            summary,
            cores: self.cpu.usage(before),
            cpu_user: delta.and_then(|cpu| percent(cpu.user, cpu.total)),
            cpu_system: delta.and_then(|cpu| percent(cpu.system, cpu.total)),
            cpu_iowait: delta.and_then(|cpu| percent(cpu.iowait?, cpu.total)),
            cpu_steal: delta.and_then(|cpu| percent(cpu.steal, cpu.total)),
            load_1: load[0],
            load_5: load[1],
            load_15: load[2],
            context_switches: rate(self.cpu.context_switches, before.context_switches),
            interrupts: rate(self.cpu.interrupts, before.interrupts),
            swap_total,
            swap_used,
            memory_cached: memory.cached,
            memory_pressure: system::memory_pressure(),
            disk_read: devices.disk.read,
            disk_write: devices.disk.write,
            network_receive: devices.network.receive,
            network_send: devices.network.send,
            devices,
            gpus,
        }
    }

    fn apply(&self, row: &mut Process, counters: Counters, total: Option<u64>, seconds: f64) {
        let Some(previous) = self.processes.get(&row.key) else {
            return;
        };
        row.cpu =
            total.and_then(|ticks| percent(counters.ticks.checked_sub(previous.ticks)?, ticks));
        row.disk = counters.bytes.and_then(|bytes| {
            let delta = bytes.checked_sub(previous.bytes?)?;
            (seconds > 0.0).then_some(delta as f64 / seconds)
        });
    }
}

fn percent(used: u64, total: u64) -> Option<f64> {
    (total > 0).then(|| 100.0 * used.min(total) as f64 / total as f64)
}
