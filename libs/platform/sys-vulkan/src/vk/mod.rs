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
mod commit_pool;
pub use commit_detach::{DetachedRows, RowsTarget};
mod commit_stats;
mod device_image;
mod dmabuf_frame;
pub use dmabuf_frame::{DmabufDraw, WriteFence};
mod dmabuf_texture;
pub use dmabuf_texture::DmabufTexture;
mod effect_pool;
mod hdr_capture;
mod hdr_pipelines;
mod hdr_scene;
mod hdr_scene_pipelines;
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
mod staging;
mod texture;
pub use texture::MAX_TEXTURE_EDGE;
mod upload;
mod upload_region;
pub use upload::Uploads;
mod submission;
pub use blur::{BlurSpec, Blurred, FrostedClient, Layer, LayerImage};
pub use canvas::{Area, Canvas, Paint};
pub use commit_stats::CommitStats;
mod display_overlay;
use ffi::*;
#[cfg(test)]
use stilra_sys_vulkan_device::device_selection;
use stilra_sys_vulkan_device::leak;
pub use stilra_sys_vulkan_device::{Device, Format, Modifier};
use stilra_sys_vulkan_device::{alloc_tag, host_import};
pub use stilra_sys_vulkan_ffi::global_priority::Outcome as GlobalPriority;
pub use stilra_sys_vulkan_ffi::{DevT, privileged_env_blocker};
use stilra_sys_vulkan_ffi::{SEMAPHORE_HANDLE_SYNC_FD, constants, ffi, llvm_trim, result};
pub use stilra_sys_vulkan_import::external;
mod memory;
pub use memory::{CanvasMemory, HeapMemory, TextureMemory};
mod mirror;
mod pipeline_build;
mod pipeline_cache;
mod pipelines;
mod pq_read;
mod quad;
#[cfg(test)]
use stilra_sys_vulkan_ffi::result::VK_TIMEOUT;
use stilra_sys_vulkan_ffi::result::check;
mod readback;
mod renderer;
pub use readback::CapturePlanes;
mod downscale;
mod scanout;
mod screen;
mod sdr;
mod shadow;
pub mod sim_counters;
pub use downscale::{Downscale, DownscaleSource, inner as downscale_inner};
pub use scanout::ScanoutImage;
pub use screen::Screen;
mod target;
mod timestamps;
mod ycbcr;

pub use pipelines::QuadPipelines;
use std::io::Result;
pub use target::OutputTarget;
pub use timestamps::{GpuSubmitTiming, GpuTiming};
mod profile_fences;
pub use profile_fences::fence_signal_ns;
mod pipeline_timing;
mod profile_wait;
pub use pipeline_timing::{PipelineTiming, profile_pipelines};
pub use ycbcr::{ChromaSite, Ycbcr, YcbcrModel};
