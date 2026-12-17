//! A dump's kernel reads, taken on the loop thread right after its gauge walk and before any
//! trace copy, so none sees the copy's heap. `/proc/self/smaps` and `smaps_rollup` each walk
//! every page table (about 4 ms apiece for the Vulkan wm); with `dump-rollup-from-smaps` the
//! rollup is summed from smaps instead of read.
use super::{BeforeCopy, ProcessMaps};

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

#[cfg(test)]
mod tests;
