//! Client GPU dma-bufs the Vulkan renderer samples in place: no copier pass,
//! no host copy, no texture upload. The frame waits for the client's writes
//! on the GPU (`Uploads::dmabuf`).
use crate::commit::syncobj::SyncobjSurfaceOps as _;
pub(crate) use wm_gpu_model::dmabuf::Sampling;
pub(crate) mod pq_read;
mod retention;
mod sample;
pub(super) use pq_read::ImportsReads;
pub(super) use retention::ImportsRetention;
pub(super) use sample::ImportsSample;
pub(super) use stale::ImportsStale;
mod shadow;
mod stale;

use super::lost;
pub(crate) use crate::commit::dmabuf::sampled::adopt;
use crate::commit::syncobj::ShownAcquire;
use crate::state::Surface;
use crate::trace::{Event, Trace};
pub(crate) use pq_read::land_reads;
pub(crate) use shadow::{Bind, converted_area};
use stilra_sys_vulkan::vk::{DmabufDraw, Uploads, WriteFence};
use wm_buffer::dmabuf::Image;

use wayland_server::Resource;
use wayland_server::protocol::wl_buffer::WlBuffer;

pub(super) use wm_gpu_model::dmabuf::Imports;
