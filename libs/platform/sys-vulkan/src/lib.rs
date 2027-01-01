//! Vulkan over the system loader: instance and device setup, the allocator, textures,
//! dmabuf and host-memory import, composition pipelines, capture readback and the
//! embedded SPIR-V shaders.
//!
//! Split from `stilra-sys` so crates that do not render build without it.
#![cfg_attr(not(test), forbid(unsafe_code))]
#![cfg_attr(
    test,
    expect(unsafe_code, reason = "Frame tests build the unsafe inner canvas.")
)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub use stilra_sys_vulkan_pipelines::shaders;
pub mod vk;
