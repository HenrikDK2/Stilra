//! Client GPU dma-bufs the Vulkan renderer samples in place: no copier pass,
//! no host copy, no texture upload. The frame waits for the client's writes
//! on the GPU (`Uploads::dmabuf`).
use crate::commit::dmabuf::lease::DmabufLeaseStateOps as _;
use crate::commit::dmabuf::yuv::DmabufYuvSurfaceOps as _;
use crate::commit::lazy_leave::LazyLeaveStateOps as _;
use crate::commit::syncobj::SyncobjSurfaceOps as _;
pub(crate) use wm_gpu_model::dmabuf::Sampling;
mod color;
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
pub(super) use crate::commit::dmabuf::sampled::import::ImportsImport;
pub(super) use crate::commit::dmabuf::sampled::mode::ImportsPlacement;
pub(crate) use crate::commit::dmabuf::sampled::{adopt, converts, samples_current};
use crate::commit::syncobj::ShownAcquire;
use crate::state::{State, Surface};
use crate::trace::{Event, Trace};
pub(crate) use color::{refresh_color, restore_color_pixels};
pub(crate) use pq_read::{land_reads, pixels_color};
pub(crate) use shadow::{Bind, converted_area};
use stilra_sys_vulkan::vk::{DmabufDraw, Uploads, WriteFence};
use wm_buffer::dmabuf::Image;

use wayland_server::Resource;
use wayland_server::protocol::wl_buffer::WlBuffer;

pub(super) use wm_gpu_model::dmabuf::Imports;

/// Starts an async copy for a capture of an attachment already sampled by Vulkan.
pub(crate) fn capture_pixels(state: &mut State, index: usize) {
    // A textured-only surface keeps no pixels for the capture to read.
    state.materialize_pixels(index, crate::profile::storage::Read::Capture);
    let surface = &state.surfaces[index];

    if samples_current(&state.render.gpu, surface)
        && let Some(buffer) = surface.dma.current.clone()
    {
        state.import_lease(index, &buffer);
    }
}
