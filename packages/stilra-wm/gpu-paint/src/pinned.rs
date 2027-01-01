//! Texture uploads that read surface pixels in place.
//!
//! The commit already copied the client's damage into `Surface::pixels`. A large
//! surface's pages are imported as a transfer buffer, so composition records one GPU
//! copy instead of a second CPU copy into staging.
use std::io::Result;
use stilra_sys_vulkan_canvas::Uploads;
use wm_commit_shm::holds::MIN_PINNED_BYTES;
use wm_core_api::layout::Rect;
use wm_core_api::pixels::PixelStorage;
use wm_state::Surface;

/// [`write`] for each of `rects`.
pub fn write_all(
    uploads: &mut Uploads<'_>,
    surface: &Surface,
    rects: &[Rect],
    pixels: &PixelStorage,
    width: i32,
) -> Result<()> {
    rects
        .iter()
        .try_for_each(|&rect| write(uploads, surface, rect, pixels, width))
}

/// Uploads `rect` of texture `surface.id`, from the pinned pixels when possible and
/// through staging otherwise. Rows stored as one solid color have no pixels to read.
pub fn write(
    uploads: &mut Uploads<'_>,
    surface: &Surface,
    rect: Rect,
    pixels: &PixelStorage,
    width: i32,
) -> Result<()> {
    let solids = overrides(&surface.image.solid_rows, rect);
    let rect = wm_gpu::area(rect);

    if solids.is_empty()
        && pixels.len() >= MIN_PINNED_BYTES
        && let Some((pin, offset)) = pixels.pin()
        && uploads.write_pinned(surface.id, rect, &pin, offset, width as usize * 4)?
    {
        return Ok(());
    }

    uploads.write(surface.id, rect, pixels, solids)
}

/// Keep absolute row indices when any override is needed. Otherwise the
/// staging fallback can copy packed rows in one operation.
pub fn overrides(rows: &[Option<[u8; 4]>], rect: Rect) -> &[Option<[u8; 4]>] {
    if rows
        .get(rect.y as usize..)
        .unwrap_or_default()
        .iter()
        .take(rect.h as usize)
        .any(Option::is_some)
    {
        rows
    } else {
        &[]
    }
}

#[cfg(test)]
mod tests;
