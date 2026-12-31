//! The logical Vulkan device: choosing and opening it, its one queue, formats and
//! capabilities, timestamp queries and the ledger of tagged allocations.

#![expect(
    unsafe_code,
    reason = "This crate owns the safe wrappers for the Vulkan API."
)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod alloc_tag;
#[doc(hidden)]
pub mod bench_api;
pub mod command;
pub mod device;
pub mod device_extensions;
pub mod device_selection;
pub mod format;
pub mod host_import;
pub mod lease;
pub mod memory;
pub mod profile_wait;
mod render_device;
pub mod timestamps;

pub use device::{Device, leak};
use ffi::Handle;
pub use format::{Format, Modifier};
use instance::Instance;
use std::io::Result;
use stilra_sys_vulkan_api::vk::{GlobalPriority, GpuSubmitTiming};
use stilra_sys_vulkan_ffi::result::{check, check_wait};
use stilra_sys_vulkan_ffi::{
    DevT, SEMAPHORE_HANDLE_SYNC_FD, constants, fence_budget::FenceBudget, ffi, global_priority,
    instance, llvm_trim, loader, result,
};

#[cfg(test)]
mod open_tests;
