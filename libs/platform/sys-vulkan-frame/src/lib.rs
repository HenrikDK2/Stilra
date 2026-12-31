//! One output's recording state: the canvas, its paint and upload phases, scanout
//! and the per-frame state the commit, effect and HDR crates record with.

#![expect(
    unsafe_code,
    reason = "This crate owns the safe wrappers for the Vulkan API."
)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

use stilra_sys_vulkan_api::vk::{Area, Category, HdrSceneParams};
use stilra_sys_vulkan_device::{Device, Format, alloc_tag, host_import};
use stilra_sys_vulkan_ffi::result::check;
use stilra_sys_vulkan_ffi::{constants, ffi};
use stilra_sys_vulkan_import::external;
use stilra_sys_vulkan_memory::commit_stats::CommitStats;
use stilra_sys_vulkan_memory::{commit_pool, staging, texture, upload_region};
use stilra_sys_vulkan_pipelines::{QuadPipelines, pipelines, submission, ycbcr};
use stilra_sys_vulkan_resources::{dmabuf_texture, effect_pool, layers, target};
pub mod canvas;
pub mod dmabuf_frame;
pub mod hdr_state;
pub mod host_pixels;
pub mod memory;
pub mod mirror_state;
pub mod output_stage;
pub mod pq_state;
pub mod profile_fences;
pub mod profile_wait;
pub mod readback_state;
pub mod scanout;
pub mod screen;
pub mod shm_buffer;
pub mod timestamps;
pub mod tune;
pub mod upload;

use canvas::{Canvas, Paint};
use std::io::Result;
use target::OutputTarget;
use upload::Uploads;
pub mod dmabuf_import;
