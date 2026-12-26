//! Bounded process profiling on the same monotonic clock as legacy traces.

mod chrome;
pub mod contract;
mod control;
pub mod cpu;
mod exit;
mod heap;
pub mod opt_switches;
mod recorder;
pub use stilra_trace_resources::resources;
mod settings;
mod startup;
mod wakeups;

// Recorder begin/stop and direct sampler tests share the process-wide CPU store.
#[cfg(test)]
static CPU_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub use cpu::{
    Stats as CpuStats, kernel_samples as cpu_kernel_samples, stats as cpu_stats,
    write_samples as write_cpu_samples,
};
pub use stilra_trace_resources::json_string;
pub use stilra_trace_resources::modules::{Mapping, elf_build_id, write_build_ids, write_modules};
pub use wakeups::write_wakeups;

/// Record reserved and occupied ring storage on the profile control thread.
/// ```
/// stilra_trace::profile::start();
/// stilra_trace::profile::sample_ring_memory();
/// ```
pub fn sample_ring_memory() {
    if enabled() {
        let (reserved, resident, used) = recorder::ring_bytes();
        memory("memory:Profiler rings reserved", reserved, 0, (0, 0));
        memory("memory:Profiler rings resident", resident, 0, (0, 0));
        memory("memory:Profiler ring entries", used, 0, (0, 0));
    }
}

/// Bytes the trace rings may grow to, bytes allocated so far and bytes holding events.
/// After stop, reports the ring sizes at the end of the recording.
pub fn ring_bytes() -> (usize, usize, usize) {
    recorder::ring_bytes()
}

/// Mark a complete set of retained allocation counters from this process.
pub fn finish_memory_sample() {
    memory("memory:Sample", 0, 0, (0, 0));
}

/// Emit a named allocation counter with an optional owner ID and pixel size.
/// ```
/// stilra_trace::profile::memory("memory:Canvas", 4096, 0, (32, 32));
/// ```
pub fn memory(name: &'static str, bytes: usize, id: u32, (width, height): (i32, i32)) {
    mark(true, || {
        (
            name,
            [
                bytes as u64,
                u64::from(id),
                width.max(0) as u64,
                height.max(0) as u64,
            ],
        )
    });
}

pub use control::{Endpoint, Replier, forward_components};
pub use exit::{FlushOnExit, flush_on_exit};
pub use heap::{start_from_environment as start_heap_sampler, write_sites as write_heap_sites};
pub use recorder::{
    Pending, Snapshot, enabled, link_session_segments, lost_events, register_control_thread,
    set_session_max_bytes, snapshot, snapshot_deferred, snapshot_since, snapshot_since_deferred,
    start, start_with, started_ns, stop, write_session_status,
};
pub use settings::Settings;

/// One timed observation. Instant events carry up to four numeric arguments.
///
/// ```
/// let recording = stilra_trace::profile::stop();
/// for sample in recording.samples() {
///     println!("{} {}", sample.timestamp_ns, sample.name);
/// }
/// ```
#[derive(Clone, Copy)]
pub struct Sample {
    pub name: &'static str,
    pub timestamp_ns: u64,
    pub duration_ns: Option<u64>,
    pub args: [u64; 4],
    pub thread: usize,
    pub counter: bool,
}

/// A scoped measurement produced by [crate::span!].
///
/// ```
/// let _paint = stilra_trace::span!("paint");
/// ```
pub struct Span {
    name: &'static str,
    epoch: usize,
    timestamp_ns: u64,
    args: [u64; 4],
}

impl Span {
    /// Monotonic time at which this span began.
    pub fn timestamp_ns(&self) -> u64 {
        self.timestamp_ns
    }

    /// Set argument `index` (0..4) once the value is known, before the span ends.
    pub fn set_arg(&mut self, index: usize, value: u64) {
        self.args[index] = value;
    }
}

impl Drop for Span {
    fn drop(&mut self) {
        let duration = stilra_sys::time::monotonic_ns().saturating_sub(self.timestamp_ns);
        recorder::push(
            self.epoch,
            self.name,
            self.timestamp_ns,
            Some(duration),
            self.args,
            false,
        );
    }
}

#[doc(hidden)]
#[inline]
pub fn span(name: &'static str, args: impl FnOnce() -> [u64; 4]) -> Option<Span> {
    let epoch = recorder::epoch();
    (epoch != 0).then(|| Span {
        name,
        epoch,
        timestamp_ns: stilra_sys::time::monotonic_ns(),
        args: args(),
    })
}

/// Mark a startup phase boundary: a trace instant, plus a line in the file named by
/// `STILRA_STARTUP_MARKS` with the clocks and instruction count `just bench-stress --startup`
/// splits launches by.
///
/// ```
/// stilra_trace::profile::phase("startup:config");
/// ```
#[inline]
pub fn phase(name: &'static str) {
    mark(false, || (name, [0; 4]));
    startup::record(name, None);
}

/// [phase] for another process's event, logged as `name#tag` (only the startup mark file).
#[inline]
pub fn phase_tagged(name: &'static str, tag: u64) {
    startup::record(name, Some(tag));
}

/// [phase] the first time `seen` is unset; later calls cost one atomic swap.
#[inline]
pub fn phase_once(name: &'static str, seen: &std::sync::atomic::AtomicBool) {
    if !seen.swap(true, std::sync::atomic::Ordering::Relaxed) {
        mark(false, || (name, [0; 4]));
        if !startup::record(name, None) {
            seen.store(false, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

#[doc(hidden)]
#[inline]
pub fn mark(counter: bool, event: impl FnOnce() -> (&'static str, [u64; 4])) {
    observe(counter, || Some(event()));
}

/// Record an existing trace event if it has a structured profile representation.
#[inline]
pub fn observe(counter: bool, event: impl FnOnce() -> Option<(&'static str, [u64; 4])>) {
    let epoch = recorder::epoch();

    if epoch != 0
        && let Some((name, args)) = event()
    {
        recorder::push(
            epoch,
            name,
            stilra_sys::time::monotonic_ns(),
            None,
            args,
            counter,
        );
    }
}

/// Record an interval timed on the monotonic clock by another subsystem.
#[inline]
pub fn interval(name: &'static str, start_ns: u64, duration_ns: u64, args: [u64; 4]) {
    let epoch = recorder::epoch();

    if epoch != 0 {
        recorder::push(epoch, name, start_ns, Some(duration_ns), args, false);
    }
}

/// Record the time until the returned guard is dropped.
#[macro_export]
macro_rules! span {
    ($name:expr) => {
        $crate::span!($name, [0; 4])
    };
    ($name:expr, $args:expr) => {
        $crate::profile::span($name, || $args)
    };
}

/// Record an instant with optional numeric arguments.
#[macro_export]
macro_rules! instant {
    ($name:expr) => {
        $crate::instant!($name, [0; 4])
    };
    ($name:expr, $args:expr) => {
        $crate::profile::mark(false, || ($name, $args))
    };
}

/// Record a counter value at the current time.
#[macro_export]
macro_rules! counter {
    ($name:expr, $value:expr) => {
        $crate::profile::mark(true, || ($name, [$value, 0, 0, 0]))
    };
}

pub use crate::{counter, instant, span};
