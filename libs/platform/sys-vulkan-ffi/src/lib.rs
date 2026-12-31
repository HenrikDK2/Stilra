//! The raw Vulkan layer: struct layouts and entry points, loading the system loader or
//! one driver, the instance, result codes and fence wait bounds.
//!
//! Launch the process with `VK_LOADER_LAYERS_DISABLE=*`. Setting it at exec keeps implicit
//! layers out before any threads start, without mutating the process environment from safe,
//! potentially multithreaded Rust callers.

#![expect(
    unsafe_code,
    reason = "This crate owns the safe wrappers for the Vulkan API."
)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

#[doc(hidden)]
pub mod bench_api;
pub mod constants;
pub mod fence_budget;
pub mod ffi;
pub mod global_priority;
pub mod instance;
mod instance_icd;
pub mod llvm_trim;
pub mod loader;
mod loader_env;
mod loader_select;
pub mod result;

pub use loader_env::privileged_env_blocker;

/// Linux render-node st_rdev. Zero selects the CPU driver (lavapipe).
pub type DevT = u64;

/// `VK_EXTERNAL_SEMAPHORE_HANDLE_TYPE_SYNC_FD_BIT`.
pub const SEMAPHORE_HANDLE_SYNC_FD: u32 = 0x10;
