//! Process memory snapshot: smaps regions, allocator statistics and sample windows.

mod kernel;
mod libraries;
mod observe;
mod process;
mod smaps;
mod snapshot;

pub use kernel::{ProcessMaps, write_process};
pub use observe::{Kernel, observe, observe_queued};
pub use process::{BeforeCopy, Window, kib, write_allocator, write_windows};
pub use snapshot::write as write_snapshot;

/// A procfs report file. A failed read is logged and yields an empty text, which the writers
/// report as unknown values.
fn read_proc(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|error| {
        stilra_log::warn!("profile", path = path, error = error, "procfs read failed");
        String::new()
    })
}
