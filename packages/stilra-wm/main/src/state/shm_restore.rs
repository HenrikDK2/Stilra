//! Restoring a texture-only surface from its last shm attachment.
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

use super::{PixelStorage, Rect, State, Surface, shm_copy::diff};
use crate::handlers::Buffer;
use std::{os::unix::fs::MetadataExt, sync::Arc};
use wayland_server::protocol::wl_buffer::WlBuffer;
use wayland_server::{Resource, Weak};

pub(super) enum Source {
    /// Usable only while the client keeps the buffer.
    Live(Weak<WlBuffer>),
    Kept(WlBuffer),
}

impl Surface {
    pub(super) fn note_shm_source(&mut self, buffer: &WlBuffer) {
        // A solid image is no texture and a ten-bit one is not restored from here.
        let keep = self.image.solid_pixel.is_none()
            && buffer.is_alive()
            && buffer
                .data::<Buffer>()
                .is_some_and(|shm| !shm.ten_bit && shm.lease.roomy());
        self.image.upload.source = Some(if keep {
            Source::Kept(buffer.clone())
        } else {
            Source::Live(buffer.downgrade())
        });
    }
}

impl State {
    /// Memory only the compositor still holds: pools whose client dropped them while their
    /// image is kept here.
    pub(crate) fn kept_shm_bytes(&self) -> usize {
        let mut buffers: Vec<&Buffer> = self
            .surfaces
            .iter()
            .filter_map(|surface| match &surface.image.upload.source {
                Some(Source::Kept(buffer)) if !buffer.is_alive() => buffer.data::<Buffer>(),
                _ => None,
            })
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

    /// Publish only a complete image. A truncated or reused pool leaves the
    /// surface to the repaint request.
    pub(super) fn reimport_lost_pixels(&mut self, index: usize) -> bool {
        let surface = &self.surfaces[index];
        let (resource, verify) = match &surface.image.upload.source {
            Some(Source::Live(weak)) => (weak.upgrade().ok(), false),
            Some(Source::Kept(buffer)) => (Some(buffer.clone()), true),
            None => return false,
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
        ) || (verify && !matches_commit(&pixels, stride, surface.image.upload.rows.hashes()))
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

    let same = |(hash, &known): (u64, &u64)| known == diff::UNKNOWN || hash == known;
    let mut hashes = Vec::with_capacity(expected.len());
    if stilra_sys_pixels::row_hash::append(pixels, stride, stride, &mut hashes) {
        hashes.into_iter().zip(expected).all(same)
    } else {
        pixels
            .chunks_exact(stride)
            .map(diff::hash)
            .zip(expected)
            .all(same)
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
