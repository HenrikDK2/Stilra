//! Deterministic per-frame GPU work counters. On lavapipe they are *simulated*: exact counts
//! of recorded work, never owner-hardware evidence. `instrument` wraps the renderer's command
//! entry points once; `take` returns the work since its last call (one frame for the wm).
//!
//! Shaded pixels: each draw adds `min(viewport, scissor)` area, both defaulting to the pass's
//! render area, so a full-screen draw counts width*height. Copy bytes are image-region texels
//! at 4 bytes (every upload path is 8-bit RGBA/BGRA), so HDR readbacks are a lower bound.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

mod hooks;
pub(super) use hooks::instrument;

#[derive(Clone, Copy)]
#[repr(usize)]
pub(super) enum Counter {
    Passes,
    Draws,
    PipelineBinds,
    Barriers,
    Transitions,
    DescriptorUpdates,
    UploadBytes,
    CopyBytes,
    ShmImportBytes,
    ShadedPx,
    RenderCpuNs,
}

const COUNTERS: usize = Counter::RenderCpuNs as usize + 1;
/// These only grow, so a bench reads them beside a compositor that takes every frame.
static SUMS: [AtomicU64; COUNTERS] = [const { AtomicU64::new(0) }; COUNTERS];
/// The sums at the last [`take`].
#[cfg(not(test))]
static TAKEN: [AtomicU64; COUNTERS] = [const { AtomicU64::new(0) }; COUNTERS];
static BENCH_REGISTERED: AtomicBool = AtomicBool::new(false);
static INSTRUMENTED: AtomicBool = AtomicBool::new(false);

/// Work recorded since the previous [`take`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    pub passes: u64,
    pub draws: u64,
    pub pipeline_binds: u64,
    /// `vkCmdPipelineBarrier` calls.
    pub barriers: u64,
    /// Image barriers that change layout.
    pub transitions: u64,
    pub descriptor_updates: u64,
    /// Buffer-to-image copy bytes (commits, SHM, host pages).
    pub upload_bytes: u64,
    /// Image-to-buffer copy bytes (readbacks, captures, mirrors).
    pub copy_bytes: u64,
    /// Client pages imported as GPU buffers (zero-copy), by allocation size.
    pub shm_import_bytes: u64,
    pub shaded_px: u64,
    /// Time inside `vkQueueSubmit`; on lavapipe this is the CPU render cost (secondary signal).
    pub render_cpu_ns: u64,
}

pub(super) fn add(counter: Counter, amount: u64) {
    SUMS[counter as usize].fetch_add(amount, Relaxed);
    #[cfg(test)]
    fixtures::add(counter, amount);
}

/// A client buffer of `bytes` was imported as GPU memory.
pub(super) fn shm_import(bytes: u64) {
    add(Counter::ShmImportBytes, bytes);
}

/// Nanoseconds spent submitting one batch of recorded work.
pub(super) fn render_cpu(ns: u64) {
    add(Counter::RenderCpuNs, ns);
}

/// Work since the last call.
pub fn take() -> Frame {
    #[cfg(test)]
    let sum = fixtures::take;
    #[cfg(not(test))]
    let sum = |counter: Counter| {
        let sum = SUMS[counter as usize].load(Relaxed);
        sum.wrapping_sub(TAKEN[counter as usize].swap(sum, Relaxed))
    };

    Frame {
        passes: sum(Counter::Passes),
        draws: sum(Counter::Draws),
        pipeline_binds: sum(Counter::PipelineBinds),
        barriers: sum(Counter::Barriers),
        transitions: sum(Counter::Transitions),
        descriptor_updates: sum(Counter::DescriptorUpdates),
        upload_bytes: sum(Counter::UploadBytes),
        copy_bytes: sum(Counter::CopyBytes),
        shm_import_bytes: sum(Counter::ShmImportBytes),
        shaded_px: sum(Counter::ShadedPx),
        render_cpu_ns: sum(Counter::RenderCpuNs),
    }
}

/// Counter names in `totals` order; the `--counters` metric names of render benches.
pub const NAMES: [&str; COUNTERS] = [
    "gpu.sim.passes",
    "gpu.sim.draws",
    "gpu.sim.pipeline_binds",
    "gpu.sim.barriers",
    "gpu.sim.transitions",
    "gpu.sim.descriptor_updates",
    "gpu.sim.upload_bytes",
    "gpu.sim.copy_bytes",
    "gpu.sim.shm_import_bytes",
    "gpu.sim.shaded_px",
    "gpu.sim.render_cpu_ns",
];

fn totals(out: &mut [u64]) {
    for (slot, sum) in out.iter_mut().zip(&SUMS) {
        *slot = sum.load(Relaxed);
    }
}

/// Report these counters per iteration under `bench --counters`. Call once at bench start.
pub fn register_bench() {
    BENCH_REGISTERED.store(true, Relaxed);
    stilra_sys::bench_host::register_extra(&NAMES, totals);
}

/// Whether command instrumentation has been installed for at least one device.
pub fn is_instrumented() -> bool {
    INSTRUMENTED.load(Relaxed)
}

pub(super) fn mark_instrumented() {
    INSTRUMENTED.store(true, Relaxed);
}

/// Whether `sim_counters` should wrap commands and time submits on this device.
pub(super) fn should_instrument(is_lavapipe: bool) -> bool {
    should_instrument_for(cfg!(test), is_lavapipe, BENCH_REGISTERED.load(Relaxed))
}

fn should_instrument_for(in_test: bool, is_lavapipe: bool, bench_registered: bool) -> bool {
    in_test || is_lavapipe || bench_registered
}

#[cfg(test)]
mod fixtures;
#[cfg(test)]
pub(super) use fixtures::image_events;
#[cfg(test)]
mod tests;
