//! In-process profiling over system interfaces: CPU sampling (`perf_event_open(2)` and
//! CPU-time timers), the sampling heap allocator and the largest-allocation probe.
//!
//! Split from `stilra-sys` so crates that do not profile build without it.
#![expect(
    unsafe_code,
    reason = "This crate owns the safe wrappers for the profiling system interfaces."
)]

pub mod allocation_probe;
pub mod heap_profile;
pub mod instructions;
pub mod perf;
