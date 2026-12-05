//! Where a surface's content and buffer sit on the output.

use super::Surface;
use wm_core::layout::Rect;

impl Surface {
    pub fn buffer_rect(&self) -> Rect {
        self.buffer_rect_in(self.content())
    }

    /// Buffer rectangle when the content area is `c`.
    pub fn buffer_rect_in(&self, content: Rect) -> Rect {
        let x = if self.border && self.anchor_buffer.0 {
            content.x + content.w - self.image_w
        } else {
            content.x
        };

        let y = if self.border && self.anchor_buffer.1 {
            content.y + content.h - self.image_h
        } else {
            content.y
        };

        Rect::new(x, y, self.image_w, self.image_h)
    }

    pub fn content(&self) -> Rect {
        self.content_in(self.rect.unwrap_or_default())
    }

    /// Content area when the tile is `tile`.
    pub fn content_in(&self, tile: Rect) -> Rect {
        if self.border { tile.inset() } else { tile }
    }
}
