//! Client pixels committed into textures: staged copies, shared-memory sources,
//! detached rows and reading textures back.

#![expect(
    unsafe_code,
    reason = "This crate owns the safe wrappers for the Vulkan API."
)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

use canvas::Canvas;
use stilra_sys_vulkan_api::vk::Category;
use stilra_sys_vulkan_device::{Device, Format, alloc_tag};
use stilra_sys_vulkan_ffi::result::check;
use stilra_sys_vulkan_ffi::{constants, ffi};
use stilra_sys_vulkan_frame::{canvas, host_pixels, upload};
use stilra_sys_vulkan_memory::{commit_pool, commit_stats, staging, texture, upload_region};
use stilra_sys_vulkan_pipelines::{QuadPipelines, submission};
use upload::Uploads;
pub mod commit_copy;
pub mod commit_detach;
pub mod shm_memory;
pub mod shm_source;

/// Extension traits carrying the canvas methods of this crate.
pub mod prelude {
    pub use crate::commit_copy::bounds::CanvasBounds;
    pub use crate::commit_copy::download::CanvasDownload;
    pub use crate::commit_copy::download::timing::Observe;
    pub use crate::commit_copy::{CanvasCommitCopy, UploadsCommitCopy};
    pub use crate::commit_detach::CanvasCommitDetach;
    pub use crate::shm_source::{CanvasShmSource, UploadsShmSource};
}

/// The names unit tests share.
#[cfg(test)]
mod vk {
    pub use stilra_sys_vulkan_device::Device;
    pub use stilra_sys_vulkan_frame::canvas::Canvas;
    pub use stilra_sys_vulkan_pipelines::QuadPipelines;
}
