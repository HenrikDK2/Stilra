//! Graphics memory resources: mapped staging buffers and their reuse, device images,
//! textures and the copy regions that fill them.

#![expect(
    unsafe_code,
    reason = "This crate owns the safe wrappers for the Vulkan API."
)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

#[doc(hidden)]
pub mod bench_api;
pub mod commit_pool;
pub mod commit_regions;
pub mod commit_stats;
pub mod device_image;
pub mod import_order;
pub mod staging;
pub mod texture;
pub mod upload_region;

use stilra_sys_vulkan_api::vk::{Area, Category};
#[cfg(test)]
use stilra_sys_vulkan_device::Device;
use stilra_sys_vulkan_device::{Format, alloc_tag};
use stilra_sys_vulkan_ffi::result::check;
use stilra_sys_vulkan_ffi::{constants, ffi};
use stilra_sys_vulkan_pipelines::{QuadPipelines, pipelines};
