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
use std::collections::HashMap;
use stilra_sys_vulkan::vk::external::{ImageSize, Plane};
use stilra_sys_vulkan::vk::{Canvas, DmabufDraw, DmabufTexture, Uploads, WriteFence};
use wm_buffer::dmabuf::Image;
use wm_buffer::dmabuf::yuv::conversion::Key;

use wayland_server::Resource;
use wayland_server::protocol::wl_buffer::WlBuffer;

/// Imported client buffers, one entry per wl_buffer. Client swapchains reuse
/// two to four buffers, so each imports once.
#[derive(Default)]
pub(super) struct Imports {
    /// `None` remembers a failed import; that buffer keeps the copier path.
    /// The conversion key of a Y'CbCr import rides along; a new key imports again.
    buffers: HashMap<WlBuffer, (Option<DmabufTexture>, Option<Key>)>,
    /// Retention state: destroyed attachments and LRU/idle usage timestamps.
    retention: retention::State,
    /// Import outcome and surface id per first use, until the next compose
    /// moves them to the trace.
    events: Vec<(&'static str, u32)>,
    /// A compose ran; before the first, commits keep the copier path.
    composed: bool,
    /// How the renderer draws each surface it samples in place.
    stale: HashMap<u32, Sampling>,
    /// What the SDR shadow of each `Sampling::Convert` surface was drawn from.
    shadows: HashMap<u32, shadow::Drawn>,
    /// Half-float buffers read back as ten-bit PQ copies.
    reads: pq_read::Reads,
    /// An import reported a lost device; the next compose falls back to lavapipe.
    pub(super) lost: bool,
}

impl Imports {
    /// Imports `buffer` on first use, and a Y'CbCr buffer again when its
    /// conversion `key` changed. Returns whether the renderer samples it.
    fn sample(
        &mut self,
        canvas: &Canvas,
        (buffer, image): (&WlBuffer, &Image),
        surface: u32,
        key: Option<Key>,
    ) -> bool {
        if let Some((texture, held)) = self.buffers.get(buffer)
            && *held == key
        {
            let sampled = texture.is_some();
            if sampled {
                stilra_trace::profile::instant!("surface-cached-import", [surface.into(), 0, 0, 0]);
            }

            self.touch(buffer, stilra_sys::time::monotonic_ns());
            return sampled;
        }

        if stilra_trace::profile::enabled() && self.buffers.contains_key(buffer) {
            stilra_trace::profile::instant!("surface-reimport", [surface.into(), 0, 0, 0]);
        }

        let _import = stilra_trace::profile::span!("surface-import", [surface.into(), 0, 0, 0]);
        let texture = lost::check(lost::Point::Import)
            .and_then(|_| import(canvas, image, key))
            .map_err(|error| self.lost |= lost::is_lost(&error))
            .ok();

        let event = if texture.is_some() {
            "dmabuf-gpu-texture"
        } else {
            "dmabuf-gpu-texture-failed"
        };

        self.events.push((event, surface));

        if texture.is_none() {
            stilra_trace::profile::instant!("surface-import-failed", [surface.into(), 0, 0, 0]);
        }

        let sampled = texture.is_some();
        self.buffers.insert(buffer.clone(), (texture, key));
        self.note_import(buffer, stilra_sys::time::monotonic_ns());

        sampled
    }

    /// Moves import outcomes since the last compose to `trace`.
    pub(super) fn begin_compose(&mut self, trace: &mut Trace) {
        self.composed = true;

        for (event, surface) in self.events.drain(..) {
            trace.push(Event::Number(event, surface.into()));
        }
    }

    /// Binds the import `surface` shows for this frame. Returns false when it
    /// shows no imported buffer and needs an uploaded texture. A converted
    /// surface redraws its SDR shadow when `refresh` (new damage or path) says so.
    pub(super) fn bind(
        &mut self,
        uploads: &mut Uploads<'_>,
        surface: &Surface,
        bind: Bind,
    ) -> std::io::Result<bool> {
        let Some(&mode) = self.stale.get(&surface.id) else {
            return Ok(false);
        };

        // A resampled surface shows its physical-size pixels, not the buffer.
        let Some(buffer) = surface
            .dma
            .current
            .as_ref()
            .filter(|_| !surface.scaling.resample)
        else {
            return Ok(false);
        };

        // Re-import on workspace reveal if the GPU texture was evicted while hidden.
        if !self.buffers.contains_key(buffer)
            && let Some(image) = buffer.data::<Image>()
            && !image.inverted
            && (image.yuv.is_none() || image.format[2] != b'3')
        {
            let key = surface.current_key(image);
            self.sample(uploads.canvas(), (buffer, image), surface.id, key);
            if self.lost {
                return Err(lost::import_error());
            }
        }

        let Some((Some(texture), _)) = self.buffers.get(buffer) else {
            return Ok(false);
        };

        let writes = match surface.shown_acquire() {
            ShownAcquire::Implicit => WriteFence::Implicit,
            ShownAcquire::Signaled => WriteFence::Explicit(None),
            ShownAcquire::Fence(fence) => WriteFence::Explicit(Some(fence)),
        };

        let crop = surface.scaling.placement.map(|placement| {
            let (x, y, width, height) = placement.crop;
            [x, y, width, height]
        });

        // A scaled buffer is filtered, as the CPU path does. A cropped one keeps its texels,
        // and `Gain` filters in its shader.
        let linear = mode == Sampling::Convert
            && surface.scaling.placement.is_some_and(|placement| {
                placement.physical != (placement.crop.2, placement.crop.3)
            });
        let (id, signal_gain, crop) = match mode {
            Sampling::Gain(gain) => (surface.id, gain, crop),
            // The shadow and the output-space image place the buffer (`converted_area`).
            Sampling::Convert => (super::hdr::native_texture(surface.id), 1., None),
        };

        uploads.dmabuf(
            id,
            texture,
            DmabufDraw {
                alpha: bind.alpha,
                signal_gain,
                writes,
                crop,
                linear,
            },
        )?;

        if mode == Sampling::Convert {
            shadow::draw(uploads, surface, bind, &mut self.shadows)?;
            self.record_read(uploads, surface, bind.white)?;
        }

        stilra_trace::profile::instant!("surface-zero-copy", [surface.id.into(), 0, 0, 0]);
        Ok(true)
    }
}

fn import(canvas: &Canvas, image: &Image, key: Option<Key>) -> std::io::Result<DmabufTexture> {
    let planes: Vec<Plane<'_>> = image
        .memory_planes()
        .map(|(fd, offset, stride)| Plane {
            fd,
            offset: offset.into(),
            stride,
        })
        .collect();

    let size = ImageSize {
        width: image.width as u32,
        height: image.height as u32,
    };

    let format = copier::format(image.format);

    if let Some(key) = key.filter(|key| key.siting().y == stilra_color::ChromaOffset::End) {
        return canvas.import_bottom_sited(size, format, image.modifier, &planes, key.vulkan());
    }

    let ycbcr = key.map(Key::vulkan);

    canvas.import_dmabuf(size, format, image.modifier, &planes, ycbcr)
}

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
