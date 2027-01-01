//! Border strips of a tile.

use super::Rect;

/// Border strips of `tile` that do not overlap, so blending touches each pixel once.
#[inline]
pub fn strips(tile: Rect, width: i32) -> [Rect; 4] {
    [
        Rect::new(tile.x, tile.y, tile.w, width),
        Rect::new(tile.x, tile.y + tile.h - width, tile.w, width),
        Rect::new(tile.x, tile.y + width, width, tile.h - 2 * width),
        Rect::new(
            tile.x + tile.w - width,
            tile.y + width,
            width,
            tile.h - 2 * width,
        ),
    ]
}
