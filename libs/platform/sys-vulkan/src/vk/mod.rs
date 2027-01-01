//! Launch the process with `VK_LOADER_LAYERS_DISABLE=*`. Setting it at exec
//! keeps implicit layers out before any threads start, without mutating the
//! process environment from safe, potentially multithreaded Rust callers.
//! No display, surface, or swapchain extensions are enabled.
pub use stilra_sys_vulkan_canvas::*;

#[doc(hidden)]
pub mod bench_api;
