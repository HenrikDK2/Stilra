//! Importing other processes' GPU buffers: dma-buf planes copied into host memory with the
//! producer's implicit fences, sampled imports, and the buffer producer for test clients.

#![expect(
    unsafe_code,
    reason = "This crate owns the safe wrappers for the Vulkan API."
)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod external;

#[cfg(any(test, feature = "flow-client"))]
use stilra_sys_vulkan_device::Modifier;
use stilra_sys_vulkan_device::{Device, Format, alloc_tag, host_import, leak};
use stilra_sys_vulkan_ffi::result::{VK_SUCCESS, VK_TIMEOUT, check};
use stilra_sys_vulkan_ffi::{constants, ffi, result};
