//! Images and pure state of a canvas: output targets, effect layers and their pool,
//! blur kernels, sampled dma-buf textures and HDR parameter checks.

#![expect(
    unsafe_code,
    reason = "This crate owns the safe wrappers for the Vulkan API."
)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

use stilra_sys_vulkan_api::vk::{Area, Category, HdrSceneParams};
use stilra_sys_vulkan_device::{Format, alloc_tag};
use stilra_sys_vulkan_ffi::result::check;
use stilra_sys_vulkan_ffi::{constants, ffi};
use stilra_sys_vulkan_import::external;
use stilra_sys_vulkan_memory::{device_image, texture};
use stilra_sys_vulkan_pipelines::{QuadPipelines, pipelines, shaders, ycbcr};
pub mod blur_kernel;
pub mod coverage;
pub mod dmabuf_texture;
pub mod downscale_math;
pub mod effect_pool;
pub mod hdr_params;
pub mod layers;
pub mod stepped;
pub mod target;
