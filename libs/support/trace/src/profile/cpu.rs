//! In-process CPU sampler: samples taken only while threads burn CPU, kept as raw addresses.
//!
//! The kernel (perf) or a per-thread CPU-time timer signal handler (fallback when perf is
//! forbidden; `STILRA_PROFILE_SAMPLER=timer` forces it) walks frame pointers
//! (`stilra_sys_profiling::perf`); the status line names the mode and why. This module drains
//! the rings on a thread that sleeps in `poll` until a ring fills (no timer while idle apart
//! from a slow thread-set refresh), deduplicates stacks, tags each sample with the event-loop
//! source whose handler was running, and exports addresses plus the module map for offline
//! symbolization.
use std::{
    collections::HashMap,
    io,
    os::fd::{AsFd, AsRawFd},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    thread::JoinHandle,
    time::Duration,
};

mod export;

pub use export::write_samples;
use stilra_sys::{eventfd::EventFd, time::monotonic_ns};
use stilra_sys_profiling::perf::{CpuSampler, SamplerMode};

const DEFAULT_HZ: u64 = 199;
const RING_PAGES_LOG2: u32 = 4;
const MAX_ROWS: usize = 200_000;
const MAX_STACKS: usize = 30_000;
/// Poll timeout: how stale the covered thread set may get while nothing burns CPU.
const REFRESH_MS: i32 = 10_000;

/// Set in `Row::tid_kernel` for a sample taken in kernel mode; thread ids are far below it.
const KERNEL_BIT: u32 = 1 << 31;

#[derive(Clone, Copy)]
struct Row {
    time_ns: u64,
    /// Thread id, with `KERNEL_BIT` for kernel-mode samples (keeps the row at 24 bytes).
    tid_kernel: u32,
    stack: u32,
    source: u64,
}

impl Row {
    fn tid(self) -> u32 {
        self.tid_kernel & !KERNEL_BIT
    }

    fn kernel(self) -> bool {
        self.tid_kernel & KERNEL_BIT != 0
    }
}

#[derive(Default)]
struct Store {
    rows: Vec<Row>,
    stacks: Vec<Arc<[u64]>>,
    index: HashMap<Arc<[u64]>, u32>,
    status: String,
    dropped_rows: u64,
    lost: u64,
    uncovered: u32,
    /// Whether kernel-mode samples are recorded; `None` before a sampler opens.
    kernel_included: Option<bool>,
    kernel_rows: u64,
    hz: u64,
    started_ns: u64,
    stopped_ns: Option<u64>,
    drain_cpu_ns: Option<u64>,
}

struct Running {
    wake: EventFd,
    handle: JoinHandle<()>,
}

static STORE: Mutex<Option<Store>> = Mutex::new(None);
static RUNNING: Mutex<Option<Running>> = Mutex::new(None);
static STOP: AtomicBool = AtomicBool::new(false);
static DRAINED: (Mutex<u64>, Condvar) = (Mutex::new(0), Condvar::new());

fn configured_hz() -> u64 {
    std::env::var("STILRA_PROFILE_CPU_HZ")
        .ok()
        .and_then(|value| value.parse().ok())
        .filter(|hz| (10..=1000).contains(hz))
        .unwrap_or(DEFAULT_HZ)
}

/// Start sampling this process; clears earlier samples. `STILRA_PROFILE_CPU=0` disables it.
pub fn start() {
    let enabled = std::env::var("STILRA_PROFILE_CPU").as_deref() != Ok("0");
    start_with(enabled, spawn);
}

fn start_with(enabled: bool, launch: impl FnOnce(u64) -> io::Result<Running>) {
    stop();

    if !enabled {
        *STORE.lock().unwrap() = Some(Store {
            status: "disabled by STILRA_PROFILE_CPU=0".into(),
            ..Store::default()
        });
        return;
    }

    let hz = configured_hz();
    *STORE.lock().unwrap() = Some(Store {
        hz,
        started_ns: monotonic_ns(),
        status: "starting".into(),
        ..Store::default()
    });
    match launch(hz) {
        Ok(running) => *RUNNING.lock().unwrap() = Some(running),
        Err(error) => STORE.lock().unwrap().as_mut().unwrap().failed(error),
    }
}

fn spawn(hz: u64) -> io::Result<Running> {
    let wake = EventFd::new(0, false)?;
    let thread_wake = wake.try_clone()?;
    STOP.store(false, Relaxed);
    let handle = std::thread::Builder::new()
        .name("profile-cpu".into())
        .spawn(move || {
            run(hz, &thread_wake);
            if let Some(store) = STORE.lock().unwrap().as_mut() {
                store.stopped_ns = Some(monotonic_ns());
                if store.kernel_included.is_some() {
                    store.status.push_str(" (stopped)");
                }
            }
        })?;
    Ok(Running { wake, handle })
}

impl Store {
    fn failed(&mut self, error: io::Error) {
        self.status = format!("unavailable: {error} (mode=none)");
        self.stopped_ns = Some(monotonic_ns());
    }

    fn running_ns(&self) -> u64 {
        if self.started_ns == 0 {
            0
        } else {
            self.stopped_ns
                .unwrap_or_else(monotonic_ns)
                .saturating_sub(self.started_ns)
        }
    }

    fn push(&mut self, row: Row) {
        if self.rows.len() >= MAX_ROWS {
            let evicted = self.rows.drain(..MAX_ROWS / 2);
            self.dropped_rows += evicted.len() as u64;
            self.kernel_rows -= evicted.filter(|row| row.kernel()).count() as u64;
        }

        self.kernel_rows += u64::from(row.kernel());
        self.rows.push(row);
    }
}

/// Stop sampling after a final drain. Samples stay readable until [`release`] or the next start.
pub fn stop() {
    let Some(running) = RUNNING.lock().unwrap().take() else {
        return;
    };

    STOP.store(true, Relaxed);
    if let Err(error) = running.wake.signal(1) {
        eprintln!("profile CPU wake: {error}");
    }

    if running.handle.join().is_err()
        && let Some(store) = STORE.lock().unwrap().as_mut()
    {
        store.failed(io::Error::other("CPU drain thread panicked"));
    }
}

/// Stop sampling and drop all retained CPU samples and deduplicated stacks.
pub fn release() {
    stop();
    *STORE.lock().unwrap() = None;
}

/// Whether kernel-mode samples are recorded (`None` before sampling starts) and how many are retained.
pub fn kernel_samples() -> (Option<bool>, u64) {
    STORE.lock().unwrap().as_ref().map_or((None, 0), |store| {
        (store.kernel_included, store.kernel_rows)
    })
}

/// What the sampler holds: for the `cpu_sampler` section of `profiler.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub status: String,
    pub hz: u64,
    pub rows: u64,
    pub stacks: u64,
    pub dropped_rows: u64,
    pub lost: u64,
    pub uncovered_threads: u32,
    pub kernel_included: Option<bool>,
    pub kernel_rows: u64,
    pub running_ns: u64,
}

/// The sampler's counters; `None` before a sampler was ever started.
pub fn stats() -> Option<Stats> {
    let guard = STORE.lock().unwrap();
    let store = guard.as_ref()?;

    Some(Stats {
        status: store.status.clone(),
        hz: store.hz,
        rows: store.rows.len() as u64,
        stacks: store.stacks.len() as u64,
        dropped_rows: store.dropped_rows,
        lost: store.lost,
        uncovered_threads: store.uncovered,
        kernel_included: store.kernel_included,
        kernel_rows: store.kernel_rows,
        running_ns: store.running_ns(),
    })
}

/// Move samples the kernel has queued into the store, waiting briefly for the drain thread.
pub fn flush() {
    let guard = RUNNING.lock().unwrap();

    let Some(running) = guard.as_ref() else {
        return;
    };

    let before = *DRAINED.0.lock().unwrap();
    let _ = running.wake.signal(1);
    let drained = DRAINED.0.lock().unwrap();
    let _ = DRAINED
        .1
        .wait_timeout_while(drained, Duration::from_millis(500), |now| *now == before);
}

fn run(hz: u64, wake: &EventFd) {
    let mut sampler = match CpuSampler::open(hz, RING_PAGES_LOG2) {
        Ok(sampler) => sampler,
        Err(error) => {
            let hint = if error.kind() == io::ErrorKind::PermissionDenied {
                " (kernel.perf_event_paranoid forbids it; set <= 2 or grant CAP_PERFMON)"
            } else {
                ""
            };
            set_status(format!("unavailable: {error}{hint} (mode=none)"), 0, 0);
            return;
        }
    };

    let mut batch = Vec::new();

    let how = match sampler.mode() {
        SamplerMode::Perf => {
            format!(
                "perf_event_open task-clock {hz} Hz, per-thread rings, kernel frame-pointer walk"
            )
        }
        SamplerMode::Timer => format!(
            "timer_create CLOCK_THREAD_CPUTIME_ID {hz} Hz, SIGPROF handler frame-pointer walk"
        ),
    };

    set_status(
        format!(
            "mode={}: {how} ({})",
            sampler.mode().name(),
            sampler.reason()
        ),
        0,
        sampler.uncovered(),
    );

    if let Some(store) = STORE.lock().unwrap().as_mut() {
        store.kernel_included = Some(sampler.kernel_included());
    }

    loop {
        sampler.wait(wake.as_fd().as_raw_fd(), REFRESH_MS);
        let _ = wake.read();
        sampler.refresh();
        sampler.drain(&mut batch);
        absorb(&mut batch, sampler.lost(), sampler.uncovered());
        *DRAINED.0.lock().unwrap() += 1;
        DRAINED.1.notify_all();

        if STOP.load(Relaxed) {
            return;
        }
    }
}

fn set_status(status: String, lost: u64, uncovered: u32) {
    if let Some(store) = STORE.lock().unwrap().as_mut() {
        store.status = status;
        store.lost = lost;
        store.uncovered = uncovered;
    }
}

fn absorb(batch: &mut Vec<stilra_sys_profiling::perf::CpuSample>, lost: u64, uncovered: u32) {
    let dispatches = if batch.is_empty() {
        Vec::new()
    } else {
        stilra_sys::event::long_dispatches()
    };

    let drain_cpu_ns = export::drain_time(std::path::Path::new("/proc/thread-self/schedstat"));
    let mut guard = STORE.lock().unwrap();
    let Some(store) = guard.as_mut() else {
        batch.clear();
        return;
    };

    store.lost = lost;
    store.uncovered = uncovered;
    store.drain_cpu_ns = drain_cpu_ns;

    for sample in batch.drain(..) {
        let source = dispatches
            .iter()
            .rev()
            .find(|run| {
                run.tid == sample.tid
                    && run.start_ns <= sample.time_ns
                    && sample.time_ns <= run.end_ns
            })
            .map_or(0, |run| run.token);
        let next = store.stacks.len();
        let stack = match store.index.get(sample.frames.as_slice()) {
            Some(&id) => id,
            None if next < MAX_STACKS => {
                // The lookup key and export table share one immutable stack;
                // keeping two Vec allocations duplicates every sampled address.
                let frames: Arc<[u64]> = sample.frames.into();
                store.index.insert(frames.clone(), next as u32);
                store.stacks.push(frames);
                next as u32
            }
            None => u32::MAX,
        };

        store.push(Row {
            time_ns: sample.time_ns,
            tid_kernel: sample.tid | if sample.kernel { KERNEL_BIT } else { 0 },
            stack,
            source,
        });
    }
}

#[cfg(test)]
mod tests;
