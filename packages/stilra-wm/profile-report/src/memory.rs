//! `wm-profile-memory`'s snapshot writers, plus their queueing on the dump worker.

mod queued;

pub use queued::{Kernel, observe_queued};
pub use wm_profile_memory::{Window, write_allocator, write_snapshot};
