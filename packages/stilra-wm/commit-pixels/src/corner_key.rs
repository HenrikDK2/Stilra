//! What rounded-corner detection depends on, without the surface's pixels.
//!
//! `corners_from_surface` reads alpha near the four geometry corners. A textured-only
//! surface has no CPU pixels, so each commit hashes the alpha of those corner blocks
//! straight from the client's buffer. While the hash and the geometry stay the same the
//! detected radii stand; when either changes, detection runs on the corner blocks copied
//! from that buffer (`buffer_corners`). Only without a usable buffer (none attached, a
//! placed or 10-bit image) is the texture read into a temporary image once
//! (`State::detect_corners`).

use wm_commit_dmabuf::sampled_surface::SampledSurfaceOps;
mod commit;
pub mod hash;
use crate::scaled::{
    downscale::ScaledDownscaleSurfaceOps as _, texture::ScaledTextureSurfaceOps as _,
};
pub use commit::CornerOutlineState;
use hash::corner_alpha_hash;
use stilra_sys::memory::Mapping;
use wm_buffer::shm::Buffer;
use wm_commit_intake::lazy_renderer::GpuLazyRenderer;
use wm_core_api::layout::Rect;
use wm_core_api::pixels::PixelStorage;
use wm_output::scale::{resample::Source, surface::Placement};
use wm_state::{State, Surface};
pub use wm_surface_model::look::CornerKey;
use wm_surface_model::look::Corners;
use wm_window::outline::{corner_probe_area, corners_from_surface};

/// Whether corner radii come from the surface's alpha pixels (`corners_from_surface`).
#[inline]
pub fn has_pixel_corners(surface: &Surface) -> bool {
    !surface.material.force_opaque
        && (surface.window.toplevel.is_some()
            || surface.x.window.is_some()
            || surface.popups.xdg.is_some())
}

/// Whether the corner blocks can be located in the client buffer.
#[inline]
pub fn corner_key_supported(surface: &Surface) -> bool {
    surface
        .scaling
        .placement
        .is_none_or(|placement| placement.transform.is_normal())
}

/// Detection inputs for the committed state and its chosen shm read view.
pub fn corner_key(surface: &Surface, source: Option<(&Buffer, &Mapping)>) -> CornerKey {
    let mut key = CornerKey {
        geometry: surface.geometry_rect(),
        image: (surface.image.w, surface.image.h),
        placement: surface.scaling.placement,
        alpha: None,
    };

    key.alpha = source.and_then(|(buffer, map)| corner_alpha_hash(&key, surface, buffer, map));

    key
}

/// Corner radii of surface `index` after its commit, detected again only when a
/// detection input changed; `buffer` is the commit's shm buffer.
pub fn detect_corners(state: &mut State, index: usize, buffer: Option<&Buffer>) -> Corners {
    let surface = &state.surfaces[index];
    let probed = corner_probe_area(surface).is_some();
    let mapping = buffer
        .filter(|_| probed && corner_key_supported(surface))
        .and_then(|buffer| buffer.read_mapping().ok());
    let source = buffer.zip(mapping.as_ref().map(|map| &***map));
    let mut key = probed.then(|| corner_key(surface, source));

    // A commit without a buffer leaves the image, and so its corner alpha, as it was.
    if buffer.is_none()
        && let (Some(new), Some(old)) = (&mut key, &surface.decoration.corner_key)
        && new.same_shape(old)
    {
        *new = new.with_alpha_of(old);
    }

    if !(surface.image.upload.lazy && probed) {
        state.surfaces[index].decoration.corner_key = key;

        return corners_from_surface(&state.surfaces[index]);
    }

    if key == surface.decoration.corner_key && key.is_some_and(|key| key.alpha_known()) {
        return surface.decoration.corners;
    }

    state.surfaces[index].decoration.corner_key = key;

    // A texture readback allocates, faults and copies the whole image on the event
    // loop: ~50 ms per commit for a 3 Mpx window whose corner alpha follows focus.
    let surface = &state.surfaces[index];

    if let Some(corners) = source.and_then(|(buffer, map)| buffer_corners(surface, buffer, map)) {
        return corners;
    }

    detect_textured_corners(state, index)
}

/// Detection for a textured-only surface: reads the texture and the commits staged
/// for it into a temporary image, detects, and drops the image again. The surface
/// stays textured-only and its staged commits still upload with the next frame.
fn detect_textured_corners(state: &mut State, index: usize) -> Corners {
    // Avoid stalling the main thread with a multi-megabyte sync GPU readback.
    const MAX_SYNC_CORNER_READBACK_BYTES: usize = 256 * 1024;

    let surface = &state.surfaces[index];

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
    let Some(mut gpu) = state.render.gpu.take() else {
        return surface.decoration.corners;
    };

    let _read = wm_ops_base::profile::storage::read(
        surface,
        state.clock.seq,
        wm_ops_base::profile::storage::Read::Corners,
    );
    let read = gpu.read_pixels(surface.id, bytes);
    state.render.gpu = Some(gpu);
    let surface = &mut state.surfaces[index];

    let pixels = match read {
        Ok(pixels) => pixels,
        Err(error) => {
            stilra_log::warn!("renderer", "cannot read back corner pixels: {error}");

            return surface.decoration.corners;
        }
    };

    surface.restore_pixels(pixels);
    let corners = corners_from_surface(surface);
    surface.image.pixels = PixelStorage::default();
    surface.drop_native_pixels();

    corners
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

    let Some((geometry, limit)) = corner_probe_area(surface) else {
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
pub fn buffer_region(probe: Rect, placement: &Placement) -> Rect {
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

#[cfg(test)]
mod tests;
