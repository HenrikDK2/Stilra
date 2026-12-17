//! Process memory snapshot: smaps regions, allocator statistics and sample windows.

mod kernel;
mod libraries;
mod observe;
mod process;
mod smaps;
mod snapshot;

pub use kernel::{ProcessMaps, write_process};
pub use observe::observe;
pub use process::{BeforeCopy, Window, kib, write_allocator, write_windows};
pub use snapshot::write as write_snapshot;
