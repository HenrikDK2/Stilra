//! Graphics pipelines, their persistent cache, command submission and the simulation
//! counters that instrument the device functions.

#![expect(
    unsafe_code,
    reason = "This crate owns the safe wrappers for the Vulkan API."
)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

/// The checked-in SPIR-V shaders, which stay beside their sources.
#[path = "../../sys-vulkan/shaders/mod.rs"]
pub mod shaders;

mod bind;
pub mod hdr_pipelines;
pub mod hdr_scene_pipelines;
mod memory_alloc;
mod pipeline_build;
pub mod pipeline_cache;
pub mod pipeline_timing;
pub mod pipelines;
pub mod sim_counters;
pub mod submission;
pub mod ycbcr;

pub use pipelines::QuadPipelines;

use stilra_sys_vulkan_api::vk::Category;
use stilra_sys_vulkan_device::{Device, Format, alloc_tag, leak, profile_wait, timestamps};
use stilra_sys_vulkan_ffi::result::check;
use stilra_sys_vulkan_ffi::{SEMAPHORE_HANDLE_SYNC_FD, constants, ffi, llvm_trim, result};
