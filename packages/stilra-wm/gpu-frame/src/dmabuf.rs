//! Client GPU dma-bufs the Vulkan renderer samples in place: no copier pass,
//! no host copy, no texture upload. The frame waits for the client's writes
//! on the GPU (`Uploads::dmabuf`).
pub use wm_gpu_model::dmabuf::Sampling;
use wm_window::syncobj::SyncobjSurfaceOps as _;
pub mod pq_read;
pub mod retention;
pub mod sample;
pub use pq_read::ImportsReads;
pub use retention::ImportsRetention;
pub use sample::ImportsSample;
pub use stale::ImportsStale;
pub use wm_gpu_scene::shadow;
pub mod stale;

use crate::lost;
pub use pq_read::land_reads;
pub use shadow::{Bind, converted_area};
use stilra_sys_vulkan_canvas::{DmabufDraw, Uploads, WriteFence};
use wm_buffer::dmabuf::Image;
pub use wm_commit_intake::sampled::adopt;
use wm_state::Surface;
use wm_trace_model::Event;
use wm_trace_model::Trace;
use wm_window::syncobj::ShownAcquire;

use wayland_server::Resource;

pub use wm_gpu_model::dmabuf::Imports;
