//! Launch the process with `VK_LOADER_LAYERS_DISABLE=*`. Setting it at exec
//! keeps implicit layers out before any threads start, without mutating the
//! process environment from safe, potentially multithreaded Rust callers.
//! No display, surface, or swapchain extensions are enabled.
pub use stilra_sys_dmabuf::fence_info::fence_signal_ns;
pub use stilra_sys_vulkan_api::vk::Category;
pub use stilra_sys_vulkan_api::vk::ScanoutImage;
pub use stilra_sys_vulkan_commit::commit_copy::download::timing::TextureReadTiming;
pub use stilra_sys_vulkan_commit::commit_detach::{DetachedRows, RowsTarget};
pub use stilra_sys_vulkan_commit::shm_source::ShmFailure;
pub use stilra_sys_vulkan_device::alloc_tag::{
    SIMULATED as MEMORY_SIMULATED, Tally, memory_peak_growth, memory_tallies, register_bench_probe,
    reset_memory_peak, tagged_memory, write_sim_json as write_memory_gauges,
};
pub use stilra_sys_vulkan_device::{Device, Format, Modifier};
pub use stilra_sys_vulkan_effects::blur::{BlurSpec, Blurred};
pub use stilra_sys_vulkan_effects::downscale::{Downscale, DownscaleSource};
pub use stilra_sys_vulkan_effects::hdr_draw::ColorQuad;
pub use stilra_sys_vulkan_ffi::global_priority::Outcome as GlobalPriority;
pub use stilra_sys_vulkan_ffi::{DevT, privileged_env_blocker};
pub use stilra_sys_vulkan_frame::canvas::Area;
pub use stilra_sys_vulkan_frame::dmabuf_frame::{DmabufDraw, WriteFence};
pub use stilra_sys_vulkan_frame::memory::{CanvasMemory, HeapMemory, TextureMemory};
pub use stilra_sys_vulkan_frame::readback_state::{CapturePlanes, LayerImage};
pub use stilra_sys_vulkan_frame::screen::Screen;
pub use stilra_sys_vulkan_frame::shm_buffer::ShmSource;
pub use stilra_sys_vulkan_frame::timestamps::{GpuSubmitTiming, GpuTiming};
pub use stilra_sys_vulkan_hdr::display_codes::Shown;
pub use stilra_sys_vulkan_hdr::hdr_scene::{HdrPostCapture, HdrSceneParams, HdrSceneSubmit};
pub use stilra_sys_vulkan_hdr::shm_probe::ProbeFailure;
pub use stilra_sys_vulkan_import::external;
pub use stilra_sys_vulkan_memory::commit_stats::CommitStats;
pub use stilra_sys_vulkan_memory::texture::MAX_TEXTURE_EDGE;
pub use stilra_sys_vulkan_pipelines::QuadPipelines;
pub use stilra_sys_vulkan_pipelines::pipeline_timing::{PipelineTiming, profile_pipelines};
pub use stilra_sys_vulkan_pipelines::sim_counters;
pub use stilra_sys_vulkan_pipelines::ycbcr::{ChromaSite, Ycbcr, YcbcrModel};
pub use stilra_sys_vulkan_resources::dmabuf_texture::DmabufTexture;
pub use stilra_sys_vulkan_resources::downscale_math::inner as downscale_inner;
pub use stilra_sys_vulkan_resources::stepped::SteppedColor;
pub use stilra_sys_vulkan_resources::target::OutputTarget;

#[doc(hidden)]
pub mod bench_api;
mod canvas;
mod handles;
mod paint;
mod renderer;
mod uploads;

pub use canvas::Canvas;
pub use handles::{FrostedClient, Layer, Light};
pub use paint::Paint;
pub use uploads::Uploads;

use std::io::Result;
use std::os::fd::{BorrowedFd, OwnedFd};
use std::rc::Rc;
use stilra_sys::memory::{PixelMemory, PixelPin};
use stilra_sys_dmabuf::dmabuf::Udmabuf;
use stilra_sys_vulkan_pipelines::shaders;
use stilra_sys_vulkan_pipelines::shaders::Color;

/// The implementation types the public canvas types wrap.
mod inner {
    pub use stilra_sys_vulkan_effects::blur::Layer;
    pub use stilra_sys_vulkan_effects::blur::frosted::FrostedClient;
    pub use stilra_sys_vulkan_frame::canvas::{Canvas, Paint};
    pub use stilra_sys_vulkan_frame::upload::Uploads;
    pub use stilra_sys_vulkan_hdr::light::Light;
}

/// Dma-buf frames, through the crates the facade is built from.
#[cfg(test)]
mod dmabuf_frame {
    mod tests;
}
