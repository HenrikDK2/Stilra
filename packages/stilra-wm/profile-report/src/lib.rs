//! Profile bundle writers that need no `State`: the frame timeline, process memory snapshot,
//! the off-loop file writer, the `opt!` switch counter table, allocator trim and the profiler thread retention rule.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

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
