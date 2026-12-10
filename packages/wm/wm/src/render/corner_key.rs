//! What rounded-corner detection depends on, without the surface's pixels.
//!
//! `Corners::from_surface` reads alpha near the four geometry corners. A textured-only
//! surface has no CPU pixels, so each commit hashes the alpha of those corner blocks
//! straight from the client's buffer. While the hash and the geometry stay the same the
//! detected radii stand; when either changes, detection runs on the corner blocks copied
//! from that buffer (`buffer_corners`). Only without a usable buffer (none attached, a
//! placed or 10-bit image) is the texture read into a temporary image once
//! (`State::detect_corners`).

use super::Rect;
use super::outline::Corners;
use crate::handlers::Buffer;
use crate::output::scale::surface::Placement;
use crate::state::{PixelStorage, State, Surface};

/// Inputs of one corner detection.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct CornerKey {
    geometry: Rect,
    image: (i32, i32),
    placement: Option<Placement>,
    /// Alpha of the corner blocks; None when no buffer was read for the current content.
    alpha: Option<u64>,
}

impl Surface {
    /// Whether corner radii come from the surface's alpha pixels (`Corners::from_surface`).
    pub(crate) fn has_pixel_corners(&self) -> bool {
        !self.force_opaque
            && (self.top.is_some() || self.x.window.is_some() || self.popup.is_some())
    }

    /// Whether the corner blocks can be located in the client buffer.
    pub(crate) fn corner_key_supported(&self) -> bool {
        self.scaling
            .placement
            .is_none_or(|placement| placement.transform.is_normal())
    }

    /// Detection inputs for the committed state; `buffer` is the commit's shm buffer.
    pub(crate) fn corner_key(&self, buffer: Option<&Buffer>) -> CornerKey {
        let mut key = CornerKey {
            geometry: self.geometry_rect(),
            image: (self.image_w, self.image_h),
            placement: self.scaling.placement,
            alpha: None,
        };

        key.alpha = buffer.and_then(|buffer| key.hash(self, buffer));

        key
    }
}

impl CornerKey {
    /// Same geometry and placement: an unchanged image has unchanged corners.
    pub(crate) fn same_shape(&self, other: &Self) -> bool {
        (self.geometry, self.image, self.placement)
            == (other.geometry, other.image, other.placement)
    }

    pub(crate) fn with_alpha_of(mut self, other: &Self) -> Self {
        self.alpha = other.alpha;
        self
    }

    pub(crate) fn alpha_known(&self) -> bool {
        self.alpha.is_some()
    }

    /// Hash of the alpha bytes of every buffer pixel a corner probe can sample.
    fn hash(&self, surface: &Surface, buffer: &Buffer) -> Option<u64> {
        if !surface.corner_key_supported() {
            return None;
        }

        let geometry = self.geometry;
        let limit = (geometry.w.min(geometry.h) / 2 - 1).min(surface.scale.to_physical(36));
        // Probes reach `limit` pixels in from a corner; bilinear taps add one more.
        let reach = limit.max(0) + 2;
        let across = self.span(geometry.x, geometry.w, reach, true, buffer.w);
        let down = self.span(geometry.y, geometry.h, reach, false, buffer.h);
        let mut hash = 0x9E37_79B9_7F4A_7C15_u64;
        let mut block = Vec::new();

        for (y, rows) in down {
            for (x, columns) in across {
                let width = columns as usize * 4;
                block.resize(width * rows as usize, 0);
                let source = buffer.offset + y as usize * buffer.stride + x as usize * 4;
                let stride = buffer.stride;

                if !block.is_empty()
                    && !buffer.map.copy_rows(
                        source,
                        stride,
                        &mut block,
                        width,
                        width,
                        rows as usize,
                    )
                {
                    return None;
                }

                for pixel in block.as_chunks::<4>().0 {
                    hash = (hash ^ u64::from(pixel[3])).wrapping_mul(0x0000_0100_0000_01B3);
                }

                hash ^= hash >> 29;
            }
        }

        Some(hash)
    }

    /// The two buffer ranges `(start, length)` along one axis that hold the probes near
    /// the geometry edges at `start` and `start + size` (image pixels).
    fn span(&self, start: i32, size: i32, reach: i32, across: bool, limit: i32) -> [(i32, i32); 2] {
        let map = |value: i32, up: bool| -> i32 {
            let Some(placement) = self.placement else {
                return value;
            };

            let (crop, physical) = if across {
                ((placement.crop.0, placement.crop.2), placement.physical.0)
            } else {
                ((placement.crop.1, placement.crop.3), placement.physical.1)
            };
            let scaled = i64::from(value) * i64::from(crop.1);
            let physical = i64::from(physical.max(1));

            let mapped = if up {
                (scaled + physical - 1).div_euclid(physical) + 1
            } else {
                scaled.div_euclid(physical) - 1
            };

            (i64::from(crop.0) + mapped).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
        };

        let range = |from: i32, to: i32| {
            let low = map(from, false).clamp(0, limit);
            let high = map(to, true).clamp(low, limit);

            (low, high - low)
        };

        [
            range(start - 1, start + reach),
            range(start + size - reach, start + size + 1),
        ]
    }
}

impl State {
    /// Corner radii of surface `index` after its commit, detected again only when a
    /// detection input changed; `buffer` is the commit's shm buffer.
    pub(crate) fn detect_corners(&mut self, index: usize, buffer: Option<&Buffer>) -> Corners {
        let surface = &self.surfaces[index];
        let probed = surface.alpha && surface.has_pixel_corners();
        let mut key = probed.then(|| surface.corner_key(buffer));

        // A commit without a buffer leaves the image, and so its corner alpha, as it was.
        if buffer.is_none()
            && let (Some(new), Some(old)) = (&mut key, &surface.corner_key)
            && new.same_shape(old)
        {
            *new = new.with_alpha_of(old);
        }

        if !(surface.lazy && probed) {
            self.surfaces[index].corner_key = key;

            return Corners::from_surface(&self.surfaces[index]);
        }

        if key == surface.corner_key && key.is_some_and(|key| key.alpha_known()) {
            return surface.outline_corners;
        }

        self.surfaces[index].corner_key = key;

        // A texture readback allocates, faults and copies the whole image on the event
        // loop: ~50 ms per commit for a 3 Mpx window whose corner alpha follows focus.
        let surface = &self.surfaces[index];

        if let Some(corners) = buffer.and_then(|buffer| buffer_corners(surface, buffer)) {
            return corners;
        }

        self.detect_textured_corners(index)
    }

    /// Detection for a textured-only surface: reads the texture and the commits staged
    /// for it into a temporary image, detects, and drops the image again. The surface
    /// stays textured-only and its staged commits still upload with the next frame.
    fn detect_textured_corners(&mut self, index: usize) -> Corners {
        let surface = &self.surfaces[index];

        let Some(mut gpu) = self.render.gpu.take() else {
            return surface.outline_corners;
        };

        // A native-scaled texture holds the buffer-size image.
        let (width, height) = surface
            .native_scaled_image()
            .map_or((surface.image_w, surface.image_h), |image| {
                (image.width, image.height)
            });
        let mut pixels = PixelStorage::new(width.max(0) as usize * height.max(0) as usize * 4);
        let read = gpu.read_pixels(surface.id, &mut pixels);
        self.render.gpu = Some(gpu);
        let surface = &mut self.surfaces[index];

        if let Err(error) = read {
            stilra_log::warn!("renderer", "cannot read back corner pixels: {error}");

            return surface.outline_corners;
        }

        surface.restore_pixels(pixels);
        let corners = Corners::from_surface(surface);
        surface.pixels = PixelStorage::default();
        surface.drop_native_pixels();

        corners
    }
}

/// Detection on the corner blocks of the commit's shm buffer, which holds the whole
/// committed image; None when the buffer is not the surface's unplaced 8-bit image.
fn buffer_corners(surface: &Surface, buffer: &Buffer) -> Option<Corners> {
    if surface.scaling.placement.is_some()
        || buffer.ten_bit
        || (buffer.w, buffer.h) != (surface.image_w, surface.image_h)
    {
        return None;
    }

    let Some((geometry, limit)) = Corners::probe_area(surface) else {
        return Some(Corners::default());
    };

    let image = Rect::new(0, 0, buffer.w, buffer.h);
    let mut blocks = Vec::with_capacity(4);

    for block in Corners::probe_blocks(geometry, limit) {
        let block = block.clip(image);

        if block.is_empty() {
            continue;
        }

        let width = block.w as usize * 4;
        let mut pixels = vec![0; width * block.h as usize];
        let source = buffer.offset + block.y as usize * buffer.stride + block.x as usize * 4;

        if !buffer.map.copy_rows(
            source,
            buffer.stride,
            &mut pixels,
            width,
            width,
            block.h as usize,
        ) {
            return None;
        }

        blocks.push((block, pixels));
    }

    Some(Corners::detect(geometry, limit, |column, row| {
        blocks
            .iter()
            .find(|(block, _)| {
                (block.x..block.x + block.w).contains(&column)
                    && (block.y..block.y + block.h).contains(&row)
            })
            .map_or(0, |(block, pixels)| {
                let offset = ((row - block.y) * block.w + (column - block.x)) as usize * 4;
                pixels[offset + 3]
            })
    }))
}

#[cfg(test)]
#[path = "corner_key_tests.rs"]
mod tests;
