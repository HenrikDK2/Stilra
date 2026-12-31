//! Process memory snapshot: smaps regions, allocator statistics, per-client surface peaks and
//! sample windows. Needs no `State`; the dump worker queueing lives in `wm-profile-report`.

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod clients;
mod kernel;
mod libraries;
mod observe;
mod process;
mod smaps;
mod snapshot;

pub use kernel::ProcessMaps;
use kernel::write_process;
pub use observe::observe;
pub use process::{BeforeCopy, Window, write_allocator};
use process::{kib, write_windows};
pub use snapshot::write as write_snapshot;

/// A procfs report file. A failed read is logged and yields an empty text, which the writers
/// report as unknown values.
fn read_proc(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|error| {
        stilra_log::warn!("profile", path = path, error = error, "procfs read failed");
        String::new()
    })
}
