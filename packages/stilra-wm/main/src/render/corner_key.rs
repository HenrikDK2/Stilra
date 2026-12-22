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
use crate::scale::resample::Source;
use crate::state::{PixelStorage, State, Surface};
use stilra_sys::memory::Mapping;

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
        !self.material.force_opaque
            && (self.window.toplevel.is_some()
                || self.x.window.is_some()
                || self.popups.xdg.is_some())
    }

    /// Whether the corner blocks can be located in the client buffer.
    pub(crate) fn corner_key_supported(&self) -> bool {
        self.scaling
            .placement
            .is_none_or(|placement| placement.transform.is_normal())
    }

    /// Detection inputs for the committed state and its chosen shm read view.
    pub(crate) fn corner_key(&self, source: Option<(&Buffer, &Mapping)>) -> CornerKey {
        let mut key = CornerKey {
            geometry: self.geometry_rect(),
            image: (self.image.w, self.image.h),
            placement: self.scaling.placement,
            alpha: None,
        };

        key.alpha = source.and_then(|(buffer, map)| key.hash(self, buffer, map));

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
    fn hash(&self, surface: &Surface, buffer: &Buffer, map: &Mapping) -> Option<u64> {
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
                let source = buffer.offset + y as usize * buffer.stride + x as usize * 4;
                hash = hash_block(
                    hash,
                    map,
                    (source, buffer.stride),
                    (width, rows as usize),
                    &mut block,
                )?;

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

/// A size-sealed mapping lends the checked span. Only hash the pixels of
/// each probe row, never the gap between the left and right corner blocks.
fn hash_block(
    mut hash: u64,
    map: &Mapping,
    (offset, stride): (usize, usize),
    (width, rows): (usize, usize),
    scratch: &mut Vec<u8>,
) -> Option<u64> {
    if width == 0 || rows == 0 {
        return Some(hash);
    }

    let mut visit = |pixels: &[u8]| {
        for pixel in pixels.as_chunks::<4>().0 {
            hash = (hash ^ u64::from(pixel[3])).wrapping_mul(0x0000_0100_0000_01B3);
        }
    };

    if width <= stride
        && let Some(data) = map.image(offset, stride, width, rows)
    {
        for row in data.chunks(stride) {
            visit(&row[..width]);
        }
    } else {
        // Unsealed pools can shrink during the read. Keep the kernel copy.
        scratch.resize(width.checked_mul(rows)?, 0);
        if !map.copy_rows(offset, stride, scratch, width, width, rows) {
            return None;
        }
        visit(scratch);
    }

    Some(hash)
}

impl State {
    /// Corner radii of surface `index` after its commit, detected again only when a
    /// detection input changed; `buffer` is the commit's shm buffer.
    pub(crate) fn detect_corners(&mut self, index: usize, buffer: Option<&Buffer>) -> Corners {
        let surface = &self.surfaces[index];
        let probed = surface.image.alpha && surface.has_pixel_corners();
        let mapping = buffer
            .filter(|_| probed && surface.corner_key_supported())
            .and_then(|buffer| buffer.read_mapping().ok());
        let source = buffer.zip(mapping.as_ref().map(|map| &***map));
        let mut key = probed.then(|| surface.corner_key(source));

        // A commit without a buffer leaves the image, and so its corner alpha, as it was.
        if buffer.is_none()
            && let (Some(new), Some(old)) = (&mut key, &surface.decoration.corner_key)
            && new.same_shape(old)
        {
            *new = new.with_alpha_of(old);
        }

        if !(surface.image.upload.lazy && probed) {
            self.surfaces[index].decoration.corner_key = key;

            return Corners::from_surface(&self.surfaces[index]);
        }

        if key == surface.decoration.corner_key && key.is_some_and(|key| key.alpha_known()) {
            return surface.decoration.corners;
        }

        self.surfaces[index].decoration.corner_key = key;

        // A texture readback allocates, faults and copies the whole image on the event
        // loop: ~50 ms per commit for a 3 Mpx window whose corner alpha follows focus.
        let surface = &self.surfaces[index];

        if let Some(corners) = source.and_then(|(buffer, map)| buffer_corners(surface, buffer, map))
        {
            return corners;
        }

        self.detect_textured_corners(index)
    }

    /// Detection for a textured-only surface: reads the texture and the commits staged
    /// for it into a temporary image, detects, and drops the image again. The surface
    /// stays textured-only and its staged commits still upload with the next frame.
    fn detect_textured_corners(&mut self, index: usize) -> Corners {
        // Avoid stalling the main thread with a multi-megabyte sync GPU readback.
        const MAX_SYNC_CORNER_READBACK_BYTES: usize = 256 * 1024;

        let surface = &self.surfaces[index];

        // A downscale target holds no buffer-size image to read.
        if surface.downscaled() {
            return surface.decoration.corners;
        }
        // A native-scaled texture holds the buffer-size image.
        let (width, height) = surface
            .native_scaled_image()
            .map_or((surface.image.w, surface.image.h), |image| {
                (image.width, image.height)
            });
        let Some(bytes) = (width.max(0) as usize)
            .checked_mul(height.max(0) as usize)
            .and_then(|pixels| pixels.checked_mul(4))
        else {
            return surface.decoration.corners;
        };
        if bytes == 0 || bytes > MAX_SYNC_CORNER_READBACK_BYTES {
            return surface.decoration.corners;
        }
        let Some(mut gpu) = self.render.gpu.take() else {
            return surface.decoration.corners;
        };

        let _read = crate::profile::storage::read(
            surface,
            self.clock.seq,
            crate::profile::storage::Read::Corners,
        );
        let read = gpu.read_pixels(surface.id, bytes);
        self.render.gpu = Some(gpu);
        let surface = &mut self.surfaces[index];

        let pixels = match read {
            Ok(pixels) => pixels,
            Err(error) => {
                stilra_log::warn!("renderer", "cannot read back corner pixels: {error}");

                return surface.decoration.corners;
            }
        };

        surface.restore_pixels(pixels);
        let corners = Corners::from_surface(surface);
        surface.image.pixels = PixelStorage::default();
        surface.drop_native_pixels();

        corners
    }
}

/// Detection on the corner blocks of the commit's shm buffer, which holds the whole
/// committed image. A placed buffer (viewport, fractional scale) is sampled through its
/// placement as the native-scaled readback would be. None when the buffer cannot stand
/// in for the image: a transform, 10-bit pixels, or an unplaced size mismatch.
fn buffer_corners(surface: &Surface, buffer: &Buffer, map: &Mapping) -> Option<Corners> {
    let placement = surface.scaling.placement;

    if buffer.ten_bit
        || placement.is_some_and(|placement| !placement.transform.is_normal())
        || (placement.is_none() && (buffer.w, buffer.h) != (surface.image.w, surface.image.h))
    {
        return None;
    }

    let Some((geometry, limit)) = Corners::probe_area(surface) else {
        return Some(Corners::default());
    };

    let bounds = Rect::new(0, 0, buffer.w, buffer.h);
    let mut blocks = Vec::with_capacity(4);

    for probe in Corners::probe_blocks(geometry, limit) {
        let region = placement
            .map_or(probe, |placement| buffer_region(probe, &placement))
            .clip(bounds);

        if region.is_empty() {
            continue;
        }

        blocks.push((probe, region, copy_region(buffer, map, region)?));
    }

    Some(Corners::detect(geometry, limit, |column, row| {
        let Some((_, region, pixels)) = blocks.iter().find(|(probe, ..)| {
            (probe.x..probe.x + probe.w).contains(&column)
                && (probe.y..probe.y + probe.h).contains(&row)
        }) else {
            return 0;
        };

        let Some(placement) = placement else {
            let inside = (region.x..region.x + region.w).contains(&column)
                && (region.y..region.y + region.h).contains(&row);
            let offset = ((row - region.y) * region.w + (column - region.x)) as usize * 4;

            return if inside { pixels[offset + 3] } else { 0 };
        };

        // The region stands in for the whole buffer: shift the crop into it.
        let (x, y, w, h) = placement.crop;
        let shifted = Placement {
            crop: (x - region.x, y - region.y, w, h),
            ..placement
        };

        let source = Source {
            pixels,
            width: region.w,
            height: region.h,
            ten_bit: false,
        };

        source.sample(&shifted, (column, row))[3]
    }))
}

/// Buffer pixels the samples of physical `probe` read through `placement`: the mapped
/// span plus margin for rounding and the bilinear taps.
fn buffer_region(probe: Rect, placement: &Placement) -> Rect {
    const MARGIN: i64 = 2;
    let (crop_x, crop_y, crop_w, crop_h) = placement.crop;
    let (width, height) = placement.physical;
    let map = |value: i32, start: i32, length: i32, target: i32| {
        i64::from(start) + i64::from(value) * i64::from(length) / i64::from(target.max(1))
    };

    let left = map(probe.x, crop_x, crop_w, width) - MARGIN;
    let top = map(probe.y, crop_y, crop_h, height) - MARGIN;
    let right = map(probe.x + probe.w, crop_x, crop_w, width) + MARGIN;
    let bottom = map(probe.y + probe.h, crop_y, crop_h, height) + MARGIN;
    let clamp = |value: i64| value.clamp(i64::from(i32::MIN / 2), i64::from(i32::MAX / 2)) as i32;

    Rect::new(
        clamp(left),
        clamp(top),
        clamp(right - left),
        clamp(bottom - top),
    )
}

/// Packed copy of `region` (inside the buffer) of the client's pixels.
fn copy_region(buffer: &Buffer, map: &Mapping, region: Rect) -> Option<Vec<u8>> {
    let width = region.w as usize * 4;
    let mut pixels = vec![0; width * region.h as usize];
    let source = buffer.offset + region.y as usize * buffer.stride + region.x as usize * 4;

    map.copy_rows(
        source,
        buffer.stride,
        &mut pixels,
        width,
        width,
        region.h as usize,
    )
    .then_some(pixels)
}

#[cfg(feature = "unit-tests")]
mod tests;
