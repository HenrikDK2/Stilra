//! `SPA_META_Cursor`: `struct spa_meta_cursor`, optionally followed by a
//! `struct spa_meta_bitmap` and its pixels.

use super::{Point, put_bytes, put_u32, sized};
use crate::abi::meta;
use crate::{Error, Result};

/// Fields of `struct spa_meta_cursor` other than `bitmap_offset`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CursorMeta {
    /// Cursor id; 0 means no cursor data in this frame.
    pub id: u32,
    pub flags: u32,
    /// Pointer position in stream coordinates.
    pub position: Point,
    /// Hotspot inside the bitmap; meaningless without one.
    pub hotspot: Point,
}

/// Bitmap part of a cursor meta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorBitmap {
    /// `bitmap_offset = 0`: the consumer keeps the previous image.
    Unchanged,
    /// Bitmap with `offset = 0`: the cursor is invisible.
    Hidden { format: u32 },
    /// Bitmap with `height` rows of `stride` bytes right after the bitmap
    /// header. `format` is a `spa_video_format`.
    Image {
        format: u32,
        width: u32,
        height: u32,
        stride: u32,
    },
}

/// Writes a cursor meta and returns the slice for the bitmap pixels (empty
/// unless `bitmap` is [`CursorBitmap::Image`]), so the caller copies the
/// image straight into the meta area.
pub fn write_cursor<'a>(
    area: &'a mut [u8],
    cursor: &CursorMeta,
    bitmap: CursorBitmap,
) -> Result<&'a mut [u8]> {
    let (header, rest) = area
        .split_at_mut_checked(meta::CURSOR_SIZE)
        .ok_or(Error::Truncated)?;

    // Bitmap first so a too small area fails before anything is written.
    let (bitmap_offset, pixels) = match bitmap {
        CursorBitmap::Unchanged => (0, &mut [][..]),
        CursorBitmap::Hidden { format } => {
            put_bitmap(rest, format, (0, 0), 0, 0)?;
            (meta::CURSOR_SIZE, &mut [][..])
        }
        CursorBitmap::Image {
            format,
            width,
            height,
            stride,
        } => {
            let pixels = write_image(rest, format, width, height, stride)?;
            (meta::CURSOR_SIZE, pixels)
        }
    };

    put_u32(header, meta::CURSOR_ID, cursor.id)?;
    put_u32(header, meta::CURSOR_FLAGS, cursor.flags)?;
    put_point(header, meta::CURSOR_POSITION, cursor.position)?;
    put_point(header, meta::CURSOR_HOTSPOT, cursor.hotspot)?;
    put_u32(header, meta::CURSOR_BITMAP_OFFSET, bitmap_offset as u32)?;

    Ok(pixels)
}

fn write_image(
    area: &mut [u8],
    format: u32,
    width: u32,
    height: u32,
    stride: u32,
) -> Result<&mut [u8]> {
    let stride_field = i32::try_from(stride).map_err(|_| Error::TooLarge)?;
    let pixel_bytes =
        usize::try_from(u64::from(stride) * u64::from(height)).map_err(|_| Error::TooLarge)?;
    let end = meta::BITMAP_SIZE
        .checked_add(pixel_bytes)
        .ok_or(Error::TooLarge)?;

    if area.len() < end {
        return Err(Error::Truncated);
    }

    put_bitmap(
        area,
        format,
        (width, height),
        stride_field,
        meta::BITMAP_SIZE as u32,
    )?;
    area.get_mut(meta::BITMAP_SIZE..end).ok_or(Error::Truncated)
}

/// `struct spa_meta_bitmap`; `size` is the `spa_rectangle` (width, height).
fn put_bitmap(
    area: &mut [u8],
    format: u32,
    size: (u32, u32),
    stride: i32,
    offset: u32,
) -> Result<()> {
    let header = sized(area, meta::BITMAP_SIZE)?;
    let (width, height) = size;

    put_u32(header, meta::BITMAP_FORMAT, format)?;
    put_u32(header, meta::BITMAP_SIZE_FIELD, width)?;
    put_u32(header, meta::BITMAP_SIZE_FIELD + 4, height)?;
    put_bytes(header, meta::BITMAP_STRIDE, &stride.to_le_bytes())?;
    put_u32(header, meta::BITMAP_OFFSET, offset)
}

fn put_point(area: &mut [u8], offset: usize, point: Point) -> Result<()> {
    put_bytes(area, offset, &point.x.to_le_bytes())?;
    put_bytes(area, offset + 4, &point.y.to_le_bytes())
}
