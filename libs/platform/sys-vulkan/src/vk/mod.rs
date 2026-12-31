//! Launch the process with `VK_LOADER_LAYERS_DISABLE=*`. Setting it at exec
//! keeps implicit layers out before any threads start, without mutating the
//! process environment from safe, potentially multithreaded Rust callers.
//! No display, surface, or swapchain extensions are enabled.
mod alloc_tag;
#[doc(hidden)]
pub mod bench_api;
pub use alloc_tag::{
    Category, SIMULATED as MEMORY_SIMULATED, Tally, memory_peak_growth, memory_tallies,
    register_bench_probe, reset_memory_peak, tagged_memory, write_sim_json as write_memory_gauges,
};
mod blur;
mod blur_kernel;
mod blur_passes;
mod canvas;
mod capture_patch;
mod command;
mod commit_copy;
mod constants;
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
mod host_import;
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
pub mod external;
mod fence_budget;
mod ffi;
use fence_budget::FenceBudget;
mod device;
pub use device::Device;
use device::leak;
mod device_extensions;
mod device_selection;
mod format;
mod global_priority;
pub use global_priority::Outcome as GlobalPriority;
mod instance;
mod instance_icd;
mod llvm_trim;
mod loader;
mod loader_env;
mod loader_select;
pub use loader_env::privileged_env_blocker;
mod memory;
pub use memory::{CanvasMemory, HeapMemory, TextureMemory};
mod mirror;
mod pipeline_build;
mod pipeline_cache;
mod pipelines;
mod pq_read;
mod quad;
mod result;
use result::{FENCE_TIMEOUT_NS, VK_SUCCESS, VK_TIMEOUT, check, check_wait};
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
use ffi::*;
pub use format::{Format, Modifier};
use instance::Instance;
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

/// Linux render-node st_rdev. Zero selects the CPU driver (lavapipe).
pub type DevT = u64;

/// `VK_EXTERNAL_SEMAPHORE_HANDLE_TYPE_SYNC_FD_BIT`.
const SEMAPHORE_HANDLE_SYNC_FD: u32 = 0x10;
