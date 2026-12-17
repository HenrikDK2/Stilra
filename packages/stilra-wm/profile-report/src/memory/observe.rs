//! A dump's kernel reads, taken right after its gauge walk and before the trace copy, so none
//! sees the copy's heap. `/proc/self/smaps` and `smaps_rollup` each walk every page table (about
//! 4 ms apiece for the Vulkan wm); with `dump-rollup-from-smaps` the rollup is summed from smaps
//! instead of read. With `dump-kernel-on-worker` the reads are the dump worker's first job, still
//! ahead of the copy it runs, so the loop thread takes only the gauges.
use super::{BeforeCopy, ProcessMaps};
use crate::offload::Writer;
use std::sync::{Arc, OnceLock};

/// Kernel observations, set on the loop or by the dump worker's first job.
pub type Kernel = Arc<OnceLock<(BeforeCopy, ProcessMaps)>>;

/// Run `gauges`, then return the kernel observations.
pub fn observe<T>(gauges: impl FnOnce() -> T) -> (T, BeforeCopy, ProcessMaps) {
    let gauges = gauges();

    // opt-switch: owner=lead since=2026-12-17
    if !stilra_sys::opt!("dump-rollup-from-smaps") {
        let before = BeforeCopy::read();
        return (gauges, before, ProcessMaps::read());
    }
    stilra_sys::opt_active!("dump-rollup-from-smaps");

    let mut before = BeforeCopy::read_without_rollup();
    let maps = ProcessMaps::read();
    let (text, window) = maps.text();
    before.rollup_from_smaps(text, window);
    (gauges, before, maps)
}

/// Run `gauges` here; take the kernel reads here or queue them first on `writer`.
pub fn observe_queued<T>(writer: &Writer, gauges: impl FnOnce() -> T) -> (T, Kernel) {
    let kernel = Kernel::default();

    // opt-switch: owner=lead since=2026-12-17
    if !stilra_sys::opt!("dump-kernel-on-worker") {
        let (gauges, before, maps) = observe(gauges);
        let _ = kernel.set((before, maps));
        return (gauges, kernel);
    }
    stilra_sys::opt_active!("dump-kernel-on-worker");

    let gauges = gauges();
    let set = Arc::clone(&kernel);
    writer.job(move || {
        let ((), before, maps) = observe(|| ());
        let _ = set.set((before, maps));
        Ok(())
    });
    (gauges, kernel)
}

#[cfg(test)]
mod tests;
