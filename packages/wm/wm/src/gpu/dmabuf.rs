//! Client GPU dma-bufs the Vulkan renderer samples in place: no copier pass,
//! no host copy, no texture upload. The frame waits for the client's writes
//! on the GPU (`Uploads::dmabuf`).
use super::Renderer;
use crate::handlers::linux_dmabuf::{Image, copier};
use crate::scale::Scale;
use crate::state::{PixelStorage, Surface};
use crate::trace::{Event, Trace};
use std::collections::HashMap;
use stilra_sys::vk::{
    Canvas, DmabufTexture, Uploads,
    external::{ImageSize, Plane},
};

use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};

/// Imported client buffers, one entry per wl_buffer. Client swapchains reuse
/// two to four buffers, so each imports once.
#[derive(Default)]
pub(super) struct Imports {
    /// `None` remembers a failed import; that buffer keeps the copier path.
    buffers: HashMap<WlBuffer, Option<DmabufTexture>>,
    /// Import outcome and surface id per first use, until the next compose
    /// moves them to the trace.
    events: Vec<(&'static str, u32)>,
    /// Output scale at the last compose; `None` before the first.
    scale: Option<Scale>,
}

impl Imports {
    /// Imports `buffer` on first use. Returns whether the renderer samples it.
    fn sample(&mut self, canvas: &Canvas, buffer: &WlBuffer, image: &Image, surface: u32) -> bool {
        if let Some(entry) = self.buffers.get(buffer) {
            return entry.is_some();
        }

        let texture = import(canvas, image).ok();

        let event = if texture.is_some() {
            "dmabuf-gpu-texture"
        } else {
            "dmabuf-gpu-texture-failed"
        };

        self.events.push((event, surface));

        let sampled = texture.is_some();
        self.buffers.insert(buffer.clone(), texture);

        sampled
    }

    /// Moves import outcomes since the last compose to `trace` and records the
    /// output scale later commits are placed at.
    pub(super) fn begin_compose(&mut self, trace: &mut Trace, scale: Scale) {
        self.scale = Some(scale);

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

        let Some(Some(texture)) = self.buffers.get(buffer) else {
            return Ok(false);
        };

        uploads.dmabuf(surface.id, texture, alpha)?;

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

fn import(canvas: &Canvas, image: &Image) -> std::io::Result<DmabufTexture> {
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

    canvas.import_dmabuf(size, copier::format(image.format), image.modifier, &planes)
}

/// Commit-time choice for the dma-buf on `surface.pending`: true for a GPU
/// buffer (no CPU mapping) that needs the copier. False when the Vulkan
/// renderer composes and imported it, so the commit needs no copy and applies
/// as soon as earlier commits did. Ten-bit, inverted and larger-than-output
/// buffers, and failed imports, keep the copier path.
pub(crate) fn needs_copy(gpu: &mut Option<Renderer>, surface: &Surface) -> bool {
    let Some(buffer) = surface.pending.as_ref().and_then(Option::as_ref) else {
        return false;
    };

    let Some(image) = buffer.data::<Image>().filter(|image| image.map.is_none()) else {
        return false;
    };

    let Some(gpu) = gpu.as_mut().filter(|gpu| !gpu.software) else {
        return true;
    };

    let (width, height) = gpu.canvas.size();
    let size = (image.width, image.height);

    // Resampled buffers (`State::begin_scaled_import`) need their pixels.
    let unscaled = gpu.imports.scale.is_some_and(|scale| {
        let placement = surface.scaling.pending.place(size, scale);
        placement.is_ok_and(|placement| placement.is_identity(size))
    });

    let eligible = unscaled
        && !image.inverted
        && image.format[2] != b'3'
        && image.width as u32 <= width
        && image.height as u32 <= height;

    !(eligible && gpu.imports.sample(&gpu.canvas, buffer, image, surface.id))
}

/// Apply-time check: true when the renderer draws `buffer` from its import,
/// so the commit copies no pixels. Keeps `surface.pixels` sized for software
/// readers; their contents stay zero until a copier commit fills them.
pub(crate) fn sampled(gpu: &Option<Renderer>, surface: &mut Surface, buffer: &WlBuffer) -> bool {
    let imported = !surface.scaling.resample
        && gpu
            .as_ref()
            .is_some_and(|gpu| matches!(gpu.imports.buffers.get(buffer), Some(Some(_))));

    if imported {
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

    imported
}
