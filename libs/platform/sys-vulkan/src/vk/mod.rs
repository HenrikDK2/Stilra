//! Launch the process with `VK_LOADER_LAYERS_DISABLE=*`. Setting it at exec
//! keeps implicit layers out before any threads start, without mutating the
//! process environment from safe, potentially multithreaded Rust callers.
//! No display, surface, or swapchain extensions are enabled.
pub use stilra_sys_vulkan_api::vk::Category;
pub use stilra_sys_vulkan_device::alloc_tag::{
    SIMULATED as MEMORY_SIMULATED, Tally, memory_peak_growth, memory_tallies, register_bench_probe,
    reset_memory_peak, tagged_memory, write_sim_json as write_memory_gauges,
};
mod blur;
mod blur_kernel;
mod blur_passes;
mod canvas;
mod capture_patch;
mod commit_copy;
pub use commit_copy::TextureReadTiming;
mod commit_detach;
pub use commit_detach::{DetachedRows, RowsTarget};
mod dmabuf_frame;
pub use dmabuf_frame::{DmabufDraw, WriteFence};
mod dmabuf_texture;
pub use dmabuf_texture::DmabufTexture;
mod effect_pool;
mod hdr_capture;
mod hdr_scene;
pub use hdr_scene::{ColorQuad, HdrPostCapture, HdrSceneParams, HdrSceneSubmit};
mod host_pixels;
mod layers;
mod shm_probe;
pub use shm_probe::ProbeFailure;
mod shm_source;
pub use shm_source::{ShmFailure, ShmSource};
mod display_codes;
mod shm_memory;
pub use display_codes::Shown;
mod output_encode;
mod output_stage;
pub use output_stage::Light;
pub use stilra_sys_vulkan_memory::texture::MAX_TEXTURE_EDGE;
mod upload;
pub use blur::{BlurSpec, Blurred, FrostedClient, Layer, LayerImage};
pub use canvas::{Area, Canvas, Paint};
pub use stilra_sys_vulkan_memory::commit_stats::CommitStats;
pub use upload::Uploads;
mod display_overlay;
pub use stilra_sys_vulkan_device::{Device, Format, Modifier};
use stilra_sys_vulkan_device::{alloc_tag, host_import};
pub use stilra_sys_vulkan_ffi::global_priority::Outcome as GlobalPriority;
pub use stilra_sys_vulkan_ffi::{DevT, privileged_env_blocker};
use stilra_sys_vulkan_ffi::{constants, ffi};
pub use stilra_sys_vulkan_import::external;
use stilra_sys_vulkan_memory::{
    commit_pool, commit_stats, device_image, staging, texture, upload_region,
};
pub use stilra_sys_vulkan_pipelines::sim_counters;
use stilra_sys_vulkan_pipelines::{hdr_pipelines, hdr_scene_pipelines, pipeline_timing};
use stilra_sys_vulkan_pipelines::{pipelines, submission, ycbcr};
mod memory;
pub use memory::{CanvasMemory, HeapMemory, TextureMemory};
mod mirror;
mod pq_read;
mod quad;
use stilra_sys_vulkan_ffi::result::check;
mod readback;
mod renderer;
pub use readback::CapturePlanes;
mod downscale;
mod scanout;
mod screen;
mod sdr;
mod shadow;
pub use downscale::{Downscale, DownscaleSource, inner as downscale_inner};
pub use scanout::ScanoutImage;
pub use screen::Screen;
pub use shadow::SteppedColor;
mod target;
#[cfg(test)]
#[path = "../../tests/support/test_hooks.rs"]
mod test_hooks;
mod timestamps;

use std::io::Result;
pub use stilra_sys_vulkan_pipelines::QuadPipelines;
pub use target::OutputTarget;
pub use timestamps::{GpuSubmitTiming, GpuTiming};
mod profile_fences;
pub use profile_fences::fence_signal_ns;
mod profile_wait;
pub use pipeline_timing::{PipelineTiming, profile_pipelines};
pub use ycbcr::{ChromaSite, Ycbcr, YcbcrModel};
