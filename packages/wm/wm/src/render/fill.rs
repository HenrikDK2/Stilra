//! Border rectangles and the desktop fill pixel.
use wm_core::layout::Rect;

/// Border strips of `tile`, `width` pixels wide; corners overlap.
pub(crate) fn edges(tile: Rect, width: i32) -> [Rect; 4] {
    [
        Rect::new(tile.x, tile.y, tile.w, width),
        Rect::new(tile.x, tile.y + tile.h - width, tile.w, width),
        Rect::new(tile.x, tile.y, width, tile.h),
        Rect::new(tile.x + tile.w - width, tile.y, width, tile.h),
    ]
}

impl crate::state::State {
    pub(crate) fn desktop_pixel(&self) -> [u8; 4] {
        let [blue, green, red, _] = self
            .theme
            .desktop_background
            .premultiplied_argb()
            .to_le_bytes();
        [blue, green, red, 255]
    }
}

/// Border strips of `tile` that do not overlap, so blending touches each pixel once.
pub(crate) fn strips(tile: Rect, width: i32) -> [Rect; 4] {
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
