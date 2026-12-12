//! Texture uploads that read surface pixels in place.
//!
//! The commit already copied the client's damage into `Surface::pixels`. A large
//! surface's pages are imported as a transfer buffer, so composition records one GPU
//! copy instead of a second CPU copy into staging.
use crate::state::{PixelStorage, Surface};
use std::io::Result;
use stilra_sys_vulkan::vk::Uploads;
use wm_core::layout::Rect;

/// Importing pages costs a kernel page-table setup: only worth it for large surfaces.
pub(crate) const MIN_PINNED_BYTES: usize = 256 * 1024;

/// [`write`] for each of `rects`.
pub(super) fn write_all(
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
pub(super) fn write(
    uploads: &mut Uploads<'_>,
    surface: &Surface,
    rect: Rect,
    pixels: &PixelStorage,
    width: i32,
) -> Result<()> {
    let rows = rect.y as usize..(rect.y + rect.h) as usize;
    let rect = super::scene::area(rect);
    let solid = surface
        .solid_rows
        .get(rows)
        .is_some_and(|rows| rows.iter().any(Option::is_some));

    if !solid
        && pixels.len() >= MIN_PINNED_BYTES
        && let Some((pin, offset)) = pixels.pin()
        && uploads.write_pinned(surface.id, rect, &pin, offset, width as usize * 4)?
    {
        return Ok(());
    }

    uploads.write(surface.id, rect, pixels, &surface.solid_rows)
}
