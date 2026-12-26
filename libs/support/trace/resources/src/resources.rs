//! Rolling per-process resource history for the always-available recording.
//!
//! One thread samples procfs while profiling is on. Rows go into a fixed ring, so a dump can
//! include the last [`WINDOW_S`] seconds without a collector process.
mod drm;
mod export;
mod procfs;
mod sampler;

pub use export::export;
use procfs::Stat;
use std::{
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{
            AtomicBool, AtomicU64,
            Ordering::{Acquire, Relaxed, Release, SeqCst},
        },
    },
    thread::JoinHandle,
};

/// Seconds of history kept.
pub const WINDOW_S: u64 = 30;
const MAX_ROWS_PER_TICK: usize = 24;
const DEFAULT_HZ: u64 = 4;

static RUNNING: AtomicBool = AtomicBool::new(false);
/// True while the compositor event loop is idle with no pending frames.
pub(super) static COMPOSITOR_IDLE: AtomicBool = AtomicBool::new(false);
/// True while the sampler thread is infinitely parked waiting for activity.
pub(super) static SAMPLER_PARKED: AtomicBool = AtomicBool::new(false);
/// Monotonic counter bumped on compositor activity transitions so short frame
/// gaps never park the sampler.
pub(super) static ACTIVITY_GEN: AtomicU64 = AtomicU64::new(0);
static RING: Mutex<Ring> = Mutex::new(Ring::new());
static HANDLE: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);
static CLIENTS: Mutex<Vec<u32>> = Mutex::new(Vec::new());
static COMPONENTS: Mutex<Option<PathBuf>> = Mutex::new(None);
static HZ: AtomicU64 = AtomicU64::new(DEFAULT_HZ);
static TICKS: AtomicU64 = AtomicU64::new(0);
static ROWS: AtomicU64 = AtomicU64::new(0);
static CPU_NS: AtomicU64 = AtomicU64::new(0);
static HEAVY_TICKS: AtomicU64 = AtomicU64::new(0);
static HEAVY_CPU_NS: AtomicU64 = AtomicU64::new(0);
static LIGHT_CPU_NS: AtomicU64 = AtomicU64::new(0);
/// Cost and length of the ticks taken at the idle cadence, the state the idle budget is for.
static IDLE_CPU_NS: AtomicU64 = AtomicU64::new(0);
static IDLE_ELAPSED_NS: AtomicU64 = AtomicU64::new(0);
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
    /// Sampler-thread CPU the whole tick that produced this row cost.
    tick_cpu_ns: u64,
    stat: Stat,
    voluntary: u64,
    involuntary: u64,
    rss: u64,
    pss: u64,
    /// Tick of the last successful rollup, or zero when unavailable.
    pss_mono_ns: u64,
    split_valid: bool,
    pss_anon: u64,
    pss_file: u64,
    pss_shmem: u64,
    drm: drm::Sample,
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
        self.rows = Vec::new();
        self.cap = cap;
        self.next = 0;
    }

    fn release(&mut self) {
        *self = Self::new();
    }

    fn push(&mut self, row: Row) {
        if self.rows.len() < self.cap {
            self.rows.push(row);
        } else if self.cap != 0 {
            self.rows[self.next] = row;
            self.next = (self.next + 1) % self.cap;
        }
    }

    /// Stamp the tick cost on the `count` newest rows, which the tick just pushed.
    fn stamp_newest(&mut self, count: usize, cost_ns: u64) {
        let len = self.rows.len();

        for back in 1..=count.min(len) {
            let index = (self.next + len - back) % len;
            self.rows[index].tick_cpu_ns = cost_ns;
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
    [
        &TICKS,
        &ROWS,
        &CPU_NS,
        &HEAVY_TICKS,
        &HEAVY_CPU_NS,
        &LIGHT_CPU_NS,
        &IDLE_CPU_NS,
        &IDLE_ELAPSED_NS,
    ]
    .iter()
    .for_each(|counter| counter.store(0, Relaxed));
    STARTED_NS.store(stilra_sys_runtime::time::monotonic_ns(), Relaxed);
    COMPOSITOR_IDLE.store(false, SeqCst);
    SAMPLER_PARKED.store(false, SeqCst);
    ACTIVITY_GEN.fetch_add(1, Release);
    RUNNING.store(true, SeqCst);
    let handle = std::thread::Builder::new()
        .name("profile-resources".into())
        .spawn(move || sampler::run(hz))
        .ok();
    *HANDLE.lock().unwrap() = handle;
}

/// Stop sampling. History stays readable until [`release`] or the next start.
pub fn stop() {
    RUNNING.store(false, SeqCst);

    if let Some(handle) = HANDLE.lock().unwrap().take() {
        handle.thread().unpark();
        let _ = handle.join();
    }
    SAMPLER_PARKED.store(false, Release);
}

/// Tell the resource sampler whether the compositor event loop is idle.
///
/// When idle persists across a tick, the sampler records one idle-entry sample
/// and then parks with 0 wakeups/s until woken by `set_idle(false)` or `stop()`.
pub fn set_idle(idle: bool) {
    // PERF: single relaxed load when profiling is off.
    if !RUNNING.load(Relaxed) {
        return;
    }

    if !idle {
        ACTIVITY_GEN.fetch_add(1, Release);
    }

    if COMPOSITOR_IDLE.load(Acquire) == idle {
        return;
    }

    COMPOSITOR_IDLE.store(idle, SeqCst);

    // PERF: only lock/unpark when waking a parked sampler thread.
    if !idle
        && SAMPLER_PARKED.load(SeqCst)
        && let Ok(guard) = HANDLE.lock()
        && let Some(handle) = guard.as_ref()
    {
        handle.thread().unpark();
    }
}

/// Stop sampling and free the retained ring buffer.
pub fn release() {
    stop();
    RING.lock().unwrap().release();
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
    pub heavy_ticks: u64,
    pub heavy_cpu_ns: u64,
    pub light_cpu_ns: u64,
    pub elapsed_ns: u64,
    /// Cost of the ticks at the idle cadence and the time they cover (busy start excluded).
    pub idle_cpu_ns: u64,
    pub idle_elapsed_ns: u64,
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
        heavy_ticks: HEAVY_TICKS.load(Relaxed),
        heavy_cpu_ns: HEAVY_CPU_NS.load(Relaxed),
        light_cpu_ns: LIGHT_CPU_NS.load(Relaxed),
        elapsed_ns: stilra_sys_runtime::time::monotonic_ns()
            .saturating_sub(STARTED_NS.load(Relaxed)),
        idle_cpu_ns: IDLE_CPU_NS.load(Relaxed),
        idle_elapsed_ns: IDLE_ELAPSED_NS.load(Relaxed),
        ring_reserved: ring.cap * size,
        ring_resident: ring.rows.len() * size,
    }
}

#[cfg(test)]
pub(super) static TEST_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_frees_ring_and_reset_allocates_lazily() {
        let _guard = TEST_LOCK.lock().unwrap();
        let mut ring = Ring::new();
        ring.reset(1024);
        assert_eq!(ring.rows.capacity(), 0);
        assert_eq!(ring.cap, 1024);

        ring.push(Row {
            mono_ns: 1,
            pid: 1,
            source: Source::Stilra,
            heavy: false,
            tick_cpu_ns: 0,
            stat: Stat::default(),
            voluntary: 0,
            involuntary: 0,
            rss: 0,
            pss: 0,
            pss_mono_ns: 0,
            split_valid: false,
            pss_anon: 0,
            pss_file: 0,
            pss_shmem: 0,
            drm: drm::Sample::default(),
        });
        assert!(ring.rows.capacity() > 0);

        ring.release();
        assert_eq!(ring.rows.capacity(), 0);
        assert_eq!(ring.cap, 0);
        assert_eq!(ring.next, 0);

        *RING.lock().unwrap() = ring;
        release();
        let cost = overhead();
        assert_eq!(cost.ring_reserved, 0);
        assert_eq!(cost.ring_resident, 0);
    }
}
