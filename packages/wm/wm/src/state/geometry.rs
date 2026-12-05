//! Where a surface's content and buffer sit on the output.

use super::Surface;
use wm_core::layout::Rect;

impl Surface {
    pub fn buffer_rect(&self) -> Rect {
        let c = self.content();

        let x = if self.border && self.anchor_buffer.0 {
            c.x + c.w - self.image_w
        } else {
            c.x
        };

        let y = if self.border && self.anchor_buffer.1 {
            c.y + c.h - self.image_h
        } else {
            c.y
        };

        Rect::new(x, y, self.image_w, self.image_h)
    }

    pub fn content(&self) -> Rect {
        let r = self.rect.unwrap_or_default();

        if self.border { r.inset() } else { r }
    }
}
