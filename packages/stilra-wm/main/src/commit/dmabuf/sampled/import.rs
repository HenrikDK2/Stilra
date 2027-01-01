//! Importing client buffers, and marking or dropping what a surface samples.
use crate::commit::dmabuf::copier;
use crate::commit::dmabuf::sampled::surface::SampledSurfaceOps as _;
use crate::state::{PixelStorage, Surface};
use stilra_sys_vulkan::vk::external::{ImageSize, Plane};
use stilra_sys_vulkan::vk::{Canvas, DmabufTexture};
use wayland_server::Resource as _;
use wayland_server::protocol::wl_buffer::WlBuffer;
use wm_buffer::dmabuf::Image;
use wm_buffer::dmabuf::yuv::conversion::Key;
use wm_gpu::lost;
use wm_gpu_model::dmabuf::{Imports, Sampling};
use wm_state::ImportsDestroy as _;

/// Importing into the renderer's table of client buffers.
pub(crate) trait ImportsImport {
    /// Imports `buffer` on first use, and a Y'CbCr buffer again when its
    /// conversion `key` changed. Returns whether the renderer samples it.
    fn sample(
        &mut self,
        canvas: &Canvas,
        buffer: (&WlBuffer, &Image),
        surface: u32,
        key: Option<Key>,
    ) -> bool;
}

impl ImportsImport for Imports {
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

/// What a surface keeps once the renderer samples its buffer, or stops.
pub(crate) trait ImportsMark {
    /// Drops state of destroyed surface `id`.
    fn forget(&mut self, id: u32);
    /// Marks `surface.pixels` as not holding the sampled buffer, sized for it.
    fn stale_pixels(&mut self, surface: &mut Surface, mode: Sampling);
}

impl ImportsMark for Imports {
    fn forget(&mut self, id: u32) {
        self.stale.remove(&id);
        self.shadows.remove(&id);
        self.reads.forget(id);
    }

    fn stale_pixels(&mut self, surface: &mut Surface, mode: Sampling) {
        if self.stale.insert(surface.id, mode).is_none() || surface.image.pixels.touched() {
            surface.image.solid_rows.clear();
            // GPU frames resumed after a readback (capture, lease import, software
            // frame): the pages it filled and the host buffer are dead weight until the
            // next readback maps them again.
            surface.image.pixels = PixelStorage::default();
            surface.dma.drop_spare();
        }

        // A converted surface keeps the HDR image the renderer converts its buffer as.
        if mode != Sampling::Convert
            || surface
                .image
                .hdr
                .as_ref()
                .is_some_and(|image| !image.is_gpu())
        {
            surface.image.hdr = None;
        }

        surface.resize_sampled((surface.image.w, surface.image.h));
    }
}

/// When an import was last used, for retention.
pub(crate) trait ImportsUse {
    fn touch(&mut self, buffer: &WlBuffer, now: u64);
    fn note_import(&mut self, buffer: &WlBuffer, now: u64);
}

impl ImportsUse for Imports {
    fn touch(&mut self, buffer: &WlBuffer, now: u64) {
        self.retention
            .last_used
            .insert(buffer.clone(), (self.retention.tick, now));
    }

    fn note_import(&mut self, buffer: &WlBuffer, now: u64) {
        self.touch(buffer, now);
        if !buffer.is_alive() {
            self.destroyed(buffer);
        }
    }
}
