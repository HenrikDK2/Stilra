//! `wm-profile-memory`'s snapshot writers, plus their queueing on the dump worker.

mod queued;

pub use queued::{Kernel, observe_queued};
pub use wm_profile_memory::{
    BeforeCopy, ProcessMaps, Window, kib, observe, write_allocator, write_process, write_snapshot,
    write_windows,
};
