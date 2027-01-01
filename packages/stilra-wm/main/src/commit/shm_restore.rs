//! Restoring a surface's whole image from its last shm attachment: after the GPU lost the
//! only copy, and when the scale changes while only a smaller copy is left (`downscale`).
//!
//! A client may destroy its wl_buffer as soon as we send release, and a window that then
//! sits idle has no other copy of its image: without one it turns black when the GPU is
//! lost. So the shown attachment is kept, whether it was drawn whole, in part or once.
//! That is the buffer's server data (including its pool budget charge), never a
//! DirectPresent lease that would delay release. A client using much of its pool budget
//! has nothing kept, so this never makes it fail an allocation.
//!
//! Rows with a known hash must still match the commit; the client may have reused the
//! pool. Rows without one are taken as they are, as for a still-live wl_buffer.

use super::PixelStorage;
use super::Rect;
use super::State;
use super::Surface;
use crate::commit::scaled::ScaledStateOps as _;
use crate::commit::scaled::rescale::ScaledRescaleStateOps as _;
use crate::commit::scaled::texture::ScaledTextureSurfaceOps as _;
use crate::commit::shm::ShmSurfaceOps as _;
use crate::state::arrange::configure::ArrangeConfigureSurface as _;
use crate::state::layers::LayersSurface as _;
use std::os::unix::fs::MetadataExt;
use std::sync::Arc;
use wayland_server::Resource;
use wayland_server::protocol::wl_buffer::WlBuffer;
use wm_buffer::shm::Buffer;
use wm_buffer::shm::rows;

/// Largest SHM pool kept across client buffer destruction for GPU-loss recovery.
/// Larger pools (e.g. 4K browser windows) are dropped as soon as the client
/// releases them so dead memfds do not stay pinned in kernel Shmem RAM;
/// GPU loss falls back to `request_repaint()` via `restore_missing_lazy_pixels`.
const MAX_KEPT_POOL_BYTES: usize = 8 << 20;

pub(crate) use wm_commit_model::shm_source::Attachment;
pub(crate) use wm_commit_model::shm_source::Source;

/// `Surface` operations of this module.
pub(crate) trait ShmRestoreSurfaceOps {
    fn note_shm_source(&mut self, buffer: &WlBuffer);

    /// The row table is about to be dropped although the attachment still holds the image:
    /// what it knows is kept to check the attachment by.
    fn keep_source_rows(&mut self);
}

impl ShmRestoreSurfaceOps for Surface {
    fn note_shm_source(&mut self, buffer: &WlBuffer) {
        // A solid image is no texture, a ten-bit one is not restored from here,
        // wallpaper layers free their pool after drawing and repaint on configure,
        // and oversized pools are not pinned past client release.
        let keep = !self.is_wallpaper()
            && self.image.solid_pixel.is_none()
            && buffer.is_alive()
            && buffer.data::<Buffer>().is_some_and(|shm| {
                !shm.ten_bit && shm.map.len() <= MAX_KEPT_POOL_BYTES && shm.lease.roomy()
            });
        self.image.upload.source = Some(Source {
            buffer: if keep {
                Attachment::Kept(buffer.clone())
            } else {
                Attachment::Live(buffer.downgrade())
            },
            rows: Arc::default(),
        });
    }

    fn keep_source_rows(&mut self) {
        if let Some(source) = &mut self.image.upload.source
            && !self.image.upload.rows.hashes().is_empty()
        {
            source.rows = self.image.upload.rows.shared_hashes();
        }
    }
}

/// `State` operations of this module.
pub(crate) trait ShmRestoreStateOps {
    /// The texture could not provide pixels. Restore the whole attachment or
    /// mark the placeholder so that the next buffer must be imported in full.
    fn restore_missing_lazy_pixels(&mut self, index: usize) -> bool;

    /// Memory only the compositor still holds: pools whose client dropped them while their
    /// image is kept here.
    fn kept_shm_bytes(&self) -> usize;

    /// Publish only a complete image. A truncated or reused pool leaves the
    /// surface to the repaint request.
    fn reimport_pixels(&mut self, index: usize) -> bool;
}

impl ShmRestoreStateOps for State {
    fn restore_missing_lazy_pixels(&mut self, index: usize) -> bool {
        let surface = &mut self.surfaces[index];
        let bytes = surface.image.w.max(0) as usize * surface.image.h.max(0) as usize * 4;
        surface.image.upload.lazy = false;
        surface.image.upload.lost = true;
        surface.forget_native_texture();
        surface.scaling.downscale.active = false;

        let restored = self.reimport_pixels(index);
        let surface = &mut self.surfaces[index];
        surface.image.upload.rows.discard();
        if restored {
            return false;
        }

        surface.image.pixels = PixelStorage::new(bytes);
        surface.image.solid_rows.fill(None);
        if let Some(rect) = surface.rect {
            self.dirty.add(rect);
        }
        surface.request_repaint(&mut self.serial)
    }

    fn kept_shm_bytes(&self) -> usize {
        let mut buffers: Vec<&Buffer> = self
            .surfaces
            .iter()
            .filter_map(
                |surface| match surface.image.upload.source.as_ref().map(|s| &s.buffer) {
                    Some(Attachment::Kept(buffer)) if !buffer.is_alive() => buffer.data::<Buffer>(),
                    _ => None,
                },
            )
            .collect();
        let pool = |buffer: &Buffer| Arc::as_ptr(&buffer.file);
        buffers.sort_unstable_by_key(|buffer| (pool(buffer), std::ptr::from_ref(*buffer)));
        buffers.dedup_by_key(|buffer| std::ptr::from_ref(*buffer));

        buffers
            .chunk_by(|left, right| pool(left) == pool(right))
            .filter(|kept| Arc::strong_count(&kept[0].file) == kept.len())
            .filter_map(|kept| kept[0].file.metadata().ok())
            .map(|pool| pool.blocks() as usize * 512)
            .sum()
    }

    fn reimport_pixels(&mut self, index: usize) -> bool {
        let surface = &self.surfaces[index];
        let Some(source) = &surface.image.upload.source else {
            return false;
        };
        let (resource, verify) = match &source.buffer {
            Attachment::Live(weak) => (weak.upgrade().ok(), false),
            Attachment::Kept(buffer) => (Some(buffer.clone()), true),
        };
        let known = match surface.image.upload.rows.hashes() {
            [] => &source.rows,
            rows => rows,
        };
        let Some(buffer) = resource.as_ref().and_then(Resource::data::<Buffer>) else {
            return false;
        };

        if self.import_size(index, (buffer.w, buffer.h)) != (buffer.w, buffer.h)
            || buffer.alpha != surface.image.alpha
            || buffer.ten_bit
            || surface.image.ten_bit
            || surface.image.hdr.is_some()
            || surface.held.is_some()
        {
            return false;
        }

        let stride = buffer.w as usize * 4;
        let rows = buffer.h as usize;
        let Ok(map) = buffer.read_mapping() else {
            return false;
        };
        let mut pixels = PixelStorage::new(stride * rows);
        if !map.copy_rows(
            buffer.offset,
            buffer.stride,
            &mut pixels,
            stride,
            stride,
            rows,
        ) || (verify && !matches_commit(&pixels, stride, known))
        {
            return false;
        }

        let surface = &mut self.surfaces[index];
        surface.scaling.other = None;
        surface.scaling.gpu_pixels = None;
        surface.image.pixels = pixels;
        surface.image.solid_rows.clear();
        surface.set_shm_image(Rect::new(0, 0, buffer.w, buffer.h), buffer);
        surface.image.upload.lost = false;
        self.show_buffer_image(index);

        if let Some(rect) = self.surfaces[index].rect {
            self.dirty.add(rect);
        }

        true
    }
}

/// Whether every row with a known hash still holds the committed content. Check the
/// private copy, so a client cannot change it between check and use.
fn matches_commit(pixels: &[u8], stride: usize, expected: &[u64]) -> bool {
    if expected.len() != pixels.len() / stride {
        return true;
    }

    let same = |(hash, &known): (u64, &u64)| known == rows::UNKNOWN || hash == known;
    let mut hashes = Vec::with_capacity(expected.len());
    if stilra_sys_pixels::row_hash::append(pixels, stride, stride, &mut hashes) {
        hashes.into_iter().zip(expected).all(same)
    } else {
        pixels
            .chunks_exact(stride)
            .map(rows::hash)
            .zip(expected)
            .all(same)
    }
}

#[cfg(feature = "unit-tests")]
mod cap_tests;
#[cfg(feature = "unit-tests")]
mod tests;
