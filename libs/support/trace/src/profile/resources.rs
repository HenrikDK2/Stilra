//! Rolling per-process resource history for the always-available recording.
//!
//! One thread samples procfs while profiling is on. Rows go into a fixed ring, so a dump can
//! include the last [`WINDOW_S`] seconds without a collector process.
mod export;
mod procfs;
mod sampler;

pub use export::export;
use procfs::{Stat, Tag};
use std::{
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    thread::JoinHandle,
};

/// Seconds of history kept.
pub const WINDOW_S: u64 = 30;
const MAX_ROWS_PER_TICK: usize = 24;
const DEFAULT_HZ: u64 = 4;

static RUNNING: AtomicBool = AtomicBool::new(false);
static RING: Mutex<Ring> = Mutex::new(Ring::new());
static HANDLE: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);
static CLIENTS: Mutex<Vec<u32>> = Mutex::new(Vec::new());
static COMPONENTS: Mutex<Option<PathBuf>> = Mutex::new(None);
static HZ: AtomicU64 = AtomicU64::new(DEFAULT_HZ);
static TICKS: AtomicU64 = AtomicU64::new(0);
static ROWS: AtomicU64 = AtomicU64::new(0);
static CPU_NS: AtomicU64 = AtomicU64::new(0);
static STARTED_NS: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy)]
pub(super) enum Source {
    Stilra,
    Component,
    Client,
}

/// One sampled process at one tick.
#[derive(Clone, Copy)]
pub(super) struct Row {
    mono_ns: u64,
    pid: u32,
    source: Source,
    heavy: bool,
    stat: Stat,
    voluntary: u64,
    involuntary: u64,
    rss: u64,
    pss: u64,
    pss_anon: u64,
    pss_file: u64,
    pss_shmem: u64,
    engines: [(Tag, u64); 2],
    memory: [(Tag, u64); 2],
}

struct Ring {
    rows: Vec<Row>,
    next: usize,
    cap: usize,
}

impl Ring {
    const fn new() -> Self {
        Self {
            rows: Vec::new(),
            next: 0,
            cap: 0,
        }
    }

    fn reset(&mut self, cap: usize) {
        self.rows = Vec::with_capacity(cap);
        self.cap = cap;
        self.next = 0;
    }

    fn push(&mut self, row: Row) {
        if self.rows.len() < self.cap {
            self.rows.push(row);
        } else if self.cap != 0 {
            self.rows[self.next] = row;
            self.next = (self.next + 1) % self.cap;
        }
    }
}

/// Sampling rate in hertz, from `STILRA_PROFILE_RESOURCE_HZ` (4–10).
fn configured_hz() -> u64 {
    std::env::var("STILRA_PROFILE_RESOURCE_HZ")
        .ok()
        .and_then(|value| value.parse().ok())
        .filter(|hz| (4..=10).contains(hz))
        .unwrap_or(DEFAULT_HZ)
}

/// Start sampling; clears earlier history. A second call restarts.
pub fn start() {
    stop();
    let hz = configured_hz();
    HZ.store(hz, Relaxed);
    RING.lock()
        .unwrap()
        .reset((hz * WINDOW_S) as usize * MAX_ROWS_PER_TICK);
    [&TICKS, &ROWS, &CPU_NS]
        .iter()
        .for_each(|counter| counter.store(0, Relaxed));
    STARTED_NS.store(stilra_sys::time::monotonic_ns(), Relaxed);
    RUNNING.store(true, Relaxed);
    let handle = std::thread::Builder::new()
        .name("profile-resources".into())
        .spawn(move || sampler::run(hz))
        .ok();
    *HANDLE.lock().unwrap() = handle;
}

/// Stop sampling. History stays readable until the next start.
pub fn stop() {
    RUNNING.store(false, Relaxed);

    if let Some(handle) = HANDLE.lock().unwrap().take() {
        handle.thread().unpark();
        let _ = handle.join();
    }
}

/// Publish the Wayland client pids the compositor knows about.
pub fn set_clients(pids: &[u32]) {
    let mut clients = CLIENTS.lock().unwrap();
    clients.clear();
    clients.extend_from_slice(pids);
}

/// Name the compositor's profile socket so component sockets (`<name>.<pid>`) can be found.
pub fn set_component_socket(socket: PathBuf) {
    *COMPONENTS.lock().unwrap() = Some(socket);
}

/// The sampler's own cost since start.
#[derive(Clone, Copy, Debug)]
pub struct Overhead {
    pub hz: u64,
    pub ticks: u64,
    pub rows: u64,
    pub cpu_ns: u64,
    pub elapsed_ns: u64,
    pub ring_reserved: usize,
    pub ring_resident: usize,
}

pub fn overhead() -> Overhead {
    let ring = RING.lock().unwrap();
    let size = size_of::<Row>();

    Overhead {
        hz: HZ.load(Relaxed),
        ticks: TICKS.load(Relaxed),
        rows: ROWS.load(Relaxed),
        cpu_ns: CPU_NS.load(Relaxed),
        elapsed_ns: stilra_sys::time::monotonic_ns().saturating_sub(STARTED_NS.load(Relaxed)),
        ring_reserved: ring.cap * size,
        ring_resident: ring.rows.len() * size,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn samples_this_process_and_exports_json_lines() {
        super::start();
        std::thread::sleep(std::time::Duration::from_millis(700));
        super::stop();
        let mut out = Vec::new();
        super::export(&mut out, 0).unwrap();
        let text = String::from_utf8(out).unwrap();
        let first = text.lines().next().expect("at least one tick");
        assert!(first.contains(&format!(r#""pid":{}"#, std::process::id())));
        assert!(first.contains(r#""source":"stilra""#));
        assert!(super::overhead().ticks >= 2);
    }
}
