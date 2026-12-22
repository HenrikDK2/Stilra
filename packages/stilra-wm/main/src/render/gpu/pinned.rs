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
    let solids = overrides(&surface.image.solid_rows, rect);
    let rect = super::scene::area(rect);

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
fn overrides(rows: &[Option<[u8; 4]>], rect: Rect) -> &[Option<[u8; 4]>] {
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

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;

    #[stilra_unit::test]
    fn only_overrides_inside_the_upload_block_a_packed_copy() {
        let color = Some([7, 19, 31, 127]);
        let rows = [color, None, None, color];
        let band = Rect::new(0, 1, 72, 2);
        assert!(overrides(&rows, band).is_empty());
        assert!(overrides(&[], band).is_empty());
        assert_eq!(overrides(&rows, Rect::new(1, 2, 4, 2)), rows);
        assert_eq!(overrides(&rows[..1], Rect::new(0, 0, 72, 4)), &rows[..1]);
    }
}
