//! Profile bundle writers: the frame timeline, process memory snapshot, the off-loop file writer,
//! the `opt!` switch counter table, allocator trim, the profiler thread retention rule and, in
//! [`compositor`], what is written from a running compositor's `State`.

#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]

pub mod compositor;
pub mod frames;
pub mod gauges;
pub mod memory;
pub mod offload;
pub use wm_profile_report_api::opt;
pub use wm_profile_report_api::private;
pub mod retention;
pub use wm_profile_report_api::trim;

#[cfg(test)]
mod scored;
