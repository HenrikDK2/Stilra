//! Client GPU dma-bufs the Vulkan renderer samples in place: no copier pass,
//! no host copy, no texture upload. The frame waits for the client's writes
//! on the GPU (`Uploads::dmabuf`).
use crate::commit::color::ColorSurfaceOps as _;
use crate::commit::dmabuf::lease::DmabufLeaseStateOps as _;
use crate::commit::dmabuf::yuv::DmabufYuvSurfaceOps as _;
use crate::commit::lazy_leave::LazyLeaveStateOps as _;
use crate::commit::syncobj::SyncobjSurfaceOps as _;
mod color;
mod placement;
pub(crate) mod pq_read;
mod retention;
mod sample;
pub(super) use placement::ImportsPlacement;
pub(super) use pq_read::ImportsReads;
pub(super) use retention::ImportsRetention;
pub(super) use sample::ImportsSample;
pub(super) use stale::ImportsStale;
mod shadow;
mod stale;

use super::{Renderer, lost};
use crate::commit::dmabuf::copier;
use crate::commit::syncobj::ShownAcquire;
use crate::state::{State, Surface};
use crate::trace::{Event, Trace};
use color::sampling;
pub(crate) use color::{Sampling, refresh_color, restore_color_pixels};
pub(crate) use placement::keeps_sampling;
pub(crate) use pq_read::{land_reads, pixels_color, read_half_float};
pub(crate) use shadow::{Bind, converted_area};
use stilra_sys_vulkan::vk::external::{ImageSize, Plane};
use stilra_sys_vulkan::vk::{Canvas, DmabufDraw, DmabufTexture, Uploads, WriteFence};
use wm_buffer::dmabuf::Image;
use wm_buffer::dmabuf::yuv::conversion::Key;

use wayland_server::Resource;
use wayland_server::protocol::wl_buffer::WlBuffer;

pub(super) use wm_gpu_model::dmabuf::Imports;

/// Commit-time choice for the dma-buf on `surface.pending`: true for a GPU
/// buffer (no CPU mapping) that needs the copier. False when the Vulkan
/// renderer composes and imported it (`Renderer::import`), so the commit needs
/// no copy and applies as soon as earlier commits did.
pub(crate) fn needs_copy(gpu: &mut Option<Renderer>, surface: &Surface, sdr: bool) -> bool {
    let Some(buffer) = surface.staged.buffer.as_set() else {
        return false;
    };

    let Some(image) = buffer.data::<Image>().filter(|image| image.map.is_none()) else {
        return false;
    };

    // Role-less cursor candidates keep a sprite after the client buffer releases.
    if crate::commit::cursor_surface::candidate(surface, image) {
        return true;
    }

    // Half-float has no copier; its captures read the PQ copy (`pq_read`).
    if surface.captured && !image.half_float() {
        return true;
    }

    let Some(gpu) = gpu.as_mut().filter(|gpu| !gpu.core.direct) else {
        return true;
    };

    let Some(mode) = sampling(image, &surface.next_color(), sdr) else {
        return true;
    };

    let size = (image.width, image.height);

    if !gpu.imports.composed {
        return true;
    }

    let Ok(placement) = surface.scaling.pending.place(size, surface.scale) else {
        return true;
    };

    if !shadow::places(mode, image, placement) {
        return true;
    }

    let key = surface.next_key(image);

    !(gpu.import(buffer, image, surface.id, key)
        && gpu.imports.places((buffer, image), mode, Some(placement)))
}

/// A GPU dma-buf leaving a KMS plane: true when the Vulkan renderer composes and
/// samples it in place, so it needs no copier import (`State::restore_lease`).
/// Direct present alone keeps the renderer composing on the GPU once it ends.
pub(crate) fn adopt(state: &mut State, index: usize, buffer: &WlBuffer) -> bool {
    let Some(gpu) = state.render.gpu.as_mut() else {
        return false;
    };
    let adjust = state.render.output_color.is_none();
    pq_read::adopt_on(gpu, &mut state.surfaces[index], adjust, buffer)
}

/// Gpu dmabuf behaviour of the renderer.
trait GpuDmabufRenderer {
    /// Imports `buffer` for sampling unless the renderer cannot draw it:
    /// inverted buffers and failed imports keep the copier path. Ten-bit RGB
    /// samples only through `Sampling::Convert` (`color::sampling`). Y'CbCr buffers sample through the conversion
    /// `key` (`Surface::next_key` at commit, `Surface::current_key` once applied).
    fn import(&mut self, buffer: &WlBuffer, image: &Image, surface: u32, key: Option<Key>) -> bool;
}

impl GpuDmabufRenderer for Renderer {
    fn import(&mut self, buffer: &WlBuffer, image: &Image, surface: u32, key: Option<Key>) -> bool {
        let eligible = !image.inverted && (image.yuv.is_none() || image.format[2] != b'3');

        eligible
            && self
                .imports
                .sample(&self.core.canvas, (buffer, image), surface, key)
    }
}

/// Apply-time check: true when the renderer draws `buffer` from its import,
/// so the commit copies no pixels. Keeps `surface.pixels` sized for software
/// readers, which import the buffer first (`Imports::restore_pixels`).
pub(crate) fn sampled(
    gpu: &mut Option<Renderer>,
    surface: &mut Surface,
    buffer: &WlBuffer,
) -> bool {
    let Some(gpu) = gpu.as_mut() else {
        return false;
    };

    let image = buffer.data::<Image>();
    let key = image.and_then(|image| surface.current_key(image));
    let mode = image
        .filter(|image| image.map.is_none() && surface.dma.active_copy.is_none())
        .and_then(|image| sampling(image, surface.current_color(), true))
        .filter(|mode| {
            let image = image.expect("sampled dma-buf data");
            let placement = surface.scaling.placement;
            placement.is_none_or(|placement| shadow::places(*mode, image, placement))
        });

    // A Y'CbCr import made under an older representation imports again.
    if let Some(mode) = mode
        && match (gpu.imports.buffers.get(buffer), image) {
            (Some((Some(_), held)), _) if *held == key => true,
            (Some((Some(_), _)), Some(image)) => gpu.import(buffer, image, surface.id, key),
            _ => false,
        }
        && gpu.imports.places(
            (buffer, image.expect("sampled dma-buf data")),
            mode,
            surface.scaling.placement,
        )
    {
        let image = image.expect("sampled dma-buf data");
        (surface.image.w, surface.image.h) = surface
            .scaling
            .placement
            .map_or((image.width, image.height), |placement| placement.physical);
        surface.scaling.other = None;
        gpu.imports.stale_pixels(surface, mode);
        return true;
    }

    gpu.imports.forget(surface.id);
    false
}

/// Whether the renderer converts the buffer `surface` shows (`Sampling::Convert`).
pub(crate) fn converts(gpu: &Option<Renderer>, surface: &Surface) -> bool {
    surface.dma.current.is_some()
        && gpu
            .as_ref()
            .is_some_and(|gpu| gpu.imports.stale.get(&surface.id) == Some(&Sampling::Convert))
}

pub(crate) fn samples_current(gpu: &Option<Renderer>, surface: &Surface) -> bool {
    surface.dma.current.is_some()
        && gpu
            .as_ref()
            .is_some_and(|gpu| gpu.imports.stale.contains_key(&surface.id))
}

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

pub(crate) fn stop_sampling(gpu: &mut Option<Renderer>, id: u32) {
    if let Some(gpu) = gpu {
        gpu.imports.forget(id);
    }
}
