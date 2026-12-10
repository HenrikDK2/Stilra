//! Vulkan over the system loader: instance and device setup, the allocator, textures,
//! dmabuf and host-memory import, composition pipelines, capture readback and the
//! embedded SPIR-V shaders.
//!
//! Split from `stilra-sys` so crates that do not render build without it.
#![expect(
    unsafe_code,
    reason = "This crate owns the safe wrappers for the Vulkan API."
)]

#[path = "../shaders/mod.rs"]
pub mod shaders;
pub mod vk;
