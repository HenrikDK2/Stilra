//! Vulkan over the system loader: instance and device setup, the allocator, textures,
//! dmabuf and host-memory import, composition pipelines, capture readback and the
//! embedded SPIR-V shaders.
//!
//! Split from `stilra-sys` so crates that do not render build without it.
#![expect(
    unsafe_code,
    reason = "This crate owns the safe wrappers for the Vulkan API."
)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub use stilra_sys_vulkan_pipelines::shaders;
pub mod vk;
