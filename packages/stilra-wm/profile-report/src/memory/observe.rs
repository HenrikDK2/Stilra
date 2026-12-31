//! A dump's kernel reads, taken right after its gauge walk and before the trace copy, so none
//! sees the copy's heap. `/proc/self/smaps` and `smaps_rollup` each walk every page table (about
//! 4 ms apiece for the Vulkan wm); the rollup is summed from smaps instead of read, and the reads
//! run as the dump worker's first job ahead of the copy, so the loop thread takes only the gauges.
use super::{BeforeCopy, ProcessMaps};
use crate::offload::Writer;
use std::sync::{Arc, OnceLock};

/// Kernel observations, set by the dump worker's first job.
pub type Kernel = Arc<OnceLock<(BeforeCopy, ProcessMaps)>>;

/// Run `gauges`, then return the kernel observations.
pub fn observe<T>(gauges: impl FnOnce() -> T) -> (T, BeforeCopy, ProcessMaps) {
    let gauges = gauges();
    let mut before = BeforeCopy::read_without_rollup();
    let maps = ProcessMaps::read();
    let (text, window) = maps.text();
    before.rollup_from_smaps(text, window);
    (gauges, before, maps)
}

/// Run `gauges` here and queue the kernel reads first on `writer`.
pub fn observe_queued<T>(writer: &Writer, gauges: impl FnOnce() -> T) -> (T, Kernel) {
    let kernel = Kernel::default();
    let gauges = gauges();
    let set = Arc::clone(&kernel);
    writer.job(move || {
        let ((), before, maps) = observe(|| ());
        if set.set((before, maps)).is_err() {
            stilra_log::warn!("profile", "kernel observations were already set");
        }
        Ok(())
    });
    (gauges, kernel)
}

#[cfg(test)]
mod tests;
