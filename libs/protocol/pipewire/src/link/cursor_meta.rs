//! Cursor metadata of a graph buffer (`SPA_META_Cursor`): position, hotspot
//! and, when the sprite changed, the bitmap.

use crate::abi::meta;
use crate::meta::{CursorBitmap, CursorMeta, Point, write_cursor};
use crate::node::VideoFormat;
use crate::{Error, Result};

use super::transport::NodeLink;

const BYTES_PER_PIXEL: usize = 4;

/// The pointer one buffer reports.
///
/// ```
/// use stilra_pipewire::link::CursorFrame;
/// let hidden = CursorFrame {
///     id: 1, position: (0, 0), hotspot: (0, 0), visible: false, bitmap: None,
/// };
/// ```
pub struct CursorFrame<'a> {
    /// Sprite serial; never 0 (the meta id 0 means "no cursor data").
    pub id: u32,
    pub position: (i32, i32),
    pub hotspot: (i32, i32),
    /// The sprite is shown; false writes an invisible bitmap.
    pub visible: bool,
    /// New sprite: width, height and ARGB8888 premultiplied rows; `None`: unchanged.
    pub bitmap: Option<(u32, u32, &'a [u8])>,
}

impl NodeLink {
    /// Writes `cursor` into graph buffer `buffer_id`; a buffer the consumer
    /// negotiated no cursor meta for cannot acknowledge a sprite.
    pub fn write_cursor(&mut self, buffer_id: u32, cursor: &CursorFrame<'_>) -> Result<()> {
        let layout = *self
            .node
            .buffer_layout(buffer_id)
            .ok_or(Error::State("buffer not negotiated"))?;

        let area = layout
            .cursor
            .ok_or(Error::State("cursor meta not negotiated"))?;

        let block = self
            .memory
            .block(layout.mem_id)
            .ok_or(Error::State("buffer memory not mapped"))?;

        let format = VideoFormat::Bgra.spa_id();
        let value = CursorMeta {
            id: cursor.id.max(1),
            flags: 0,
            position: Point {
                x: cursor.position.0,
                y: cursor.position.1,
            },
            hotspot: Point {
                x: cursor.hotspot.0,
                y: cursor.hotspot.1,
            },
        };

        let image = cursor.bitmap.filter(|_| cursor.visible);

        let sprite_size = match image {
            Some((width, _, pixels)) if cursor.visible => {
                Some(sprite(width, pixels.len(), area.size)?)
            }
            _ => None,
        };

        let bitmap = match (cursor.visible, image) {
            (false, _) => CursorBitmap::Hidden { format },
            (true, Some((width, height, _))) => CursorBitmap::Image {
                format,
                width,
                height,
                stride: sprite_size.map_or(0, |(stride, _)| stride),
            },
            (true, None) => CursorBitmap::Unchanged,
        };

        // Only a changed sprite needs memory beyond the headers.
        let mut headers = [0u8; meta::CURSOR_SIZE + meta::BITMAP_SIZE];
        let mut with_pixels;

        let bytes: &mut [u8] = match image {
            Some(_) if cursor.visible => {
                with_pixels = vec![0u8; sprite_size.map_or(0, |(_, total)| total)];
                &mut with_pixels
            }
            _ if cursor.visible => &mut headers[..meta::CURSOR_SIZE],
            _ => &mut headers,
        };

        if bytes.len() > area.size {
            return Err(Error::TooLarge);
        }

        let pixels = write_cursor(bytes, &value, bitmap)?;

        if let Some((_, _, source)) = image {
            if pixels.len() != source.len() {
                return Err(Error::Malformed("cursor image length mismatch"));
            }
            pixels.copy_from_slice(source);
        }

        block.write_bytes(area.offset, bytes)
    }
}

/// Row stride and total meta size of a sprite, checked against the meta area
/// before anything is allocated.
fn sprite(width: u32, pixels: usize, area: usize) -> Result<(u32, usize)> {
    let stride = width
        .checked_mul(BYTES_PER_PIXEL as u32)
        .ok_or(Error::TooLarge)?;
    let total = (meta::CURSOR_SIZE + meta::BITMAP_SIZE)
        .checked_add(pixels)
        .ok_or(Error::TooLarge)?;

    if total > area {
        return Err(Error::TooLarge);
    }

    Ok((stride, total))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversized_sprite_is_rejected_before_allocation() {
        assert!(sprite(u32::MAX, 0, 1 << 20).is_err());
        assert!(sprite(64, usize::MAX, 1 << 20).is_err());
        assert!(sprite(64, 1 << 30, 1 << 20).is_err());
        assert_eq!(sprite(2, 8, 1 << 20).unwrap().0, 8);
    }
}
