//! Client GPU dma-bufs the Vulkan renderer samples in place: no copier pass,
//! no host copy, no texture upload. The frame waits for the client's writes
//! on the GPU (`Uploads::dmabuf`).
use super::{Renderer, lost};
use crate::handlers::linux_dmabuf::{Image, copier, yuv::conversion::Key};
use crate::state::{PixelStorage, State, Surface};
use crate::trace::{Event, Trace};
use std::collections::{HashMap, HashSet};
use stilra_sys::vk::{
    Canvas, DmabufTexture, Uploads, WriteFence,
    external::{ImageSize, Plane},
};

use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};

/// Imported client buffers, one entry per wl_buffer. Client swapchains reuse
/// two to four buffers, so each imports once.
#[derive(Default)]
pub(super) struct Imports {
    /// `None` remembers a failed import; that buffer keeps the copier path.
    /// The conversion key of a Y'CbCr import rides along; a new key imports again.
    buffers: HashMap<WlBuffer, (Option<DmabufTexture>, Option<Key>)>,
    /// Import outcome and surface id per first use, until the next compose
    /// moves them to the trace.
    events: Vec<(&'static str, u32)>,
    /// A compose ran; before the first, commits keep the copier path.
    composed: bool,
    /// Surfaces whose pixels do not hold the buffer the renderer samples.
    stale: HashSet<u32>,
    /// An import reported a lost device; the next compose falls back to software.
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
            return texture.is_some();
        }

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

        let sampled = texture.is_some();
        self.buffers.insert(buffer.clone(), (texture, key));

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
    /// shows no imported buffer and needs an uploaded texture.
    pub(super) fn bind(
        &self,
        uploads: &mut Uploads<'_>,
        surface: &Surface,
        alpha: bool,
    ) -> std::io::Result<bool> {
        // A resampled surface shows its physical-size pixels, not the buffer.
        let Some(buffer) = surface
            .dma
            .current
            .as_ref()
            .filter(|_| !surface.scaling.resample)
        else {
            return Ok(false);
        };

        let Some((Some(texture), _)) = self.buffers.get(buffer) else {
            return Ok(false);
        };

        let writes = match surface.explicit_acquire() {
            Some(fence) => WriteFence::Explicit(fence),
            None => WriteFence::Implicit,
        };

        uploads.dmabuf(surface.id, texture, alpha, writes)?;

        Ok(true)
    }

    /// Frees imports of destroyed buffers no surface still shows. Frames in
    /// flight keep their own reference until they complete.
    pub(super) fn purge(&mut self, surfaces: &[Surface]) {
        if self.buffers.is_empty() {
            return;
        }

        let shown = |buffer: &WlBuffer| {
            surfaces
                .iter()
                .any(|surface| surface.dma.current.as_ref() == Some(buffer))
        };

        self.buffers
            .retain(|buffer, _| buffer.is_alive() || shown(buffer));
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
pub(crate) fn needs_copy(gpu: &mut Option<Renderer>, surface: &Surface) -> bool {
    let Some(buffer) = surface.pending.as_ref().and_then(Option::as_ref) else {
        return false;
    };

    let Some(image) = buffer.data::<Image>().filter(|image| image.map.is_none()) else {
        return false;
    };

    // Role-less cursor candidates keep a sprite after the client buffer releases.
    if crate::handlers::cursor_surface::candidate(surface, image) {
        return true;
    }

    // Color-managed images convert from their pixels (render/hdr_surface).
    let Some(gpu) = gpu
        .as_mut()
        .filter(|gpu| !gpu.software && surface.color.is_none())
    else {
        return true;
    };

    let size = (image.width, image.height);

    // Resampled buffers (`State::begin_scaled_import`) need their pixels.
    let unscaled = gpu.imports.composed && {
        let placement = surface.scaling.pending.place(size, surface.scale);
        placement.is_ok_and(|placement| placement.is_identity(size))
    };

    let key = image.next_key(surface);

    !(unscaled && gpu.import(buffer, image, surface.id, key))
}

/// A GPU dma-buf leaving a KMS plane: true when the Vulkan renderer composes and
/// samples it in place, so it needs no copier import (`State::restore_lease`).
/// Direct present alone keeps the renderer composing on the GPU once it ends.
pub(crate) fn adopt(state: &mut State, index: usize, buffer: &WlBuffer) -> bool {
    let Some(image) = buffer.data::<Image>().filter(|image| image.map.is_none()) else {
        return false;
    };

    if super::scene::software(state) {
        return false;
    }

    let surface = &mut state.surfaces[index];

    let Some(gpu) = state.gpu.as_mut().filter(|_| !surface.scaling.resample) else {
        return false;
    };

    let key = image.current_key(surface);
    let adopted = gpu.import(buffer, image, surface.id, key);

    if adopted {
        gpu.imports.stale_pixels(surface);
    }

    adopted
}

impl Renderer {
    /// Imports `buffer` for sampling unless the renderer cannot draw it as is:
    /// ten-bit, inverted and larger-than-output buffers, and failed imports,
    /// keep the copier path. Y'CbCr buffers sample through the conversion
    /// `key` (`Image::next_key` at commit, `Image::current_key` once applied).
    fn import(&mut self, buffer: &WlBuffer, image: &Image, surface: u32, key: Option<Key>) -> bool {
        let (width, height) = self.canvas.size();
        let eligible = !image.inverted
            && image.format[2] != b'3'
            && image.width as u32 <= width
            && image.height as u32 <= height;

        eligible
            && self
                .imports
                .sample(&self.canvas, (buffer, image), surface, key)
    }
}

impl Imports {
    /// Software composition reads surface pixels, which in-place sampling never
    /// filled: starts the asynchronous copier import of each shown surface with
    /// stale pixels (`State::import_lease`). Until it lands the surface shows its
    /// previous pixels, or black; later commits take the copier path.
    /// `shown_only` leaves hidden surfaces stale; leaving Vulkan for good restores them all.
    pub(super) fn restore_pixels(&mut self, state: &mut State, shown_only: bool) {
        if self.stale.is_empty() {
            return;
        }

        for index in 0..state.surfaces.len() {
            let surface = &state.surfaces[index];
            let shown = surface.rect.is_some() || surface.visual.is_some();

            if shown_only && !shown || !self.stale.remove(&surface.id) {
                continue;
            }

            if let Some(buffer) = surface.dma.current.clone() {
                state.import_lease(index, &buffer);
            }
        }
    }

    /// Drops state of destroyed surface `id`.
    pub(super) fn forget(&mut self, id: u32) {
        self.stale.remove(&id);
    }

    /// Marks `surface.pixels` as not holding the sampled buffer, sized for it.
    fn stale_pixels(&mut self, surface: &mut Surface) {
        self.stale.insert(surface.id);

        let rows = surface.image_h as usize;
        let bytes = surface.image_w as usize * 4 * rows;

        if surface.pixels.len() != bytes {
            surface.pixels = PixelStorage::new(bytes);
        }

        surface
            .solid_rows
            .resize(if surface.alpha { rows } else { 0 }, None);
        surface.solid_rows.fill(None);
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
    let key = image.and_then(|image| image.current_key(surface));

    // A Y'CbCr import made under an older representation imports again.
    let imported = !surface.scaling.resample
        && match (gpu.imports.buffers.get(buffer), image) {
            (Some((Some(_), held)), _) if *held == key => true,
            (Some((Some(_), _)), Some(image)) => gpu.import(buffer, image, surface.id, key),
            _ => false,
        };

    if imported {
        gpu.imports.stale_pixels(surface);
    } else {
        gpu.imports.stale.remove(&surface.id);
    }

    imported
}
