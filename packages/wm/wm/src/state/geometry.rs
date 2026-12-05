//! Where a surface's content and buffer sit on the output.

use super::Surface;
use wm_core::layout::Rect;

impl Surface {
    pub fn buffer_rect(&self) -> Rect {
        self.buffer_rect_in(self.content())
    }

    /// Window geometry inside the image: what layout, borders and focus
    /// treat as the window. CSD shadows lie outside it.
    pub fn geometry_rect(&self) -> Rect {
        self.geometry
            .unwrap_or_else(|| Rect::new(0, 0, self.image_w, self.image_h))
    }

    /// Buffer rectangle when the content area is `c`.
    pub fn buffer_rect_in(&self, content: Rect) -> Rect {
        let geometry = self.geometry_rect();

        let x = if self.border && self.anchor_buffer.0 {
            content.x + content.w - geometry.x - geometry.w
        } else {
            content.x - geometry.x
        };

        let y = if self.border && self.anchor_buffer.1 {
            content.y + content.h - geometry.y - geometry.h
        } else {
            content.y - geometry.y
        };

        Rect::new(x, y, self.image_w, self.image_h)
    }

    /// Sets `geometry` from the committed logical window geometry at `scale`,
    /// clamped to the image. Returns whether it changed.
    pub fn refresh_geometry(&mut self, output: crate::scale::Scale) -> bool {
        let scale = self.output_scale(output);
        let image = Rect::new(0, 0, self.image_w, self.image_h);

        // X11 clients state their shadow as `_GTK_FRAME_EXTENTS`; the
        // window geometry is the image minus those margins.
        let extents_geometry = self.xextents.map(|[left, right, top, bottom]| {
            let [left, right, top, bottom] =
                [left, right, top, bottom].map(|extent| scale.to_physical(extent));

            (
                left,
                top,
                self.image_w - left - right,
                self.image_h - top - bottom,
            )
        });

        let geometry = self
            .window_geometry
            .map(|logical| scale.rect_to_physical(logical))
            .or(extents_geometry)
            .map(|(x, y, w, h)| Rect::new(x, y, w, h).clip(image))
            .filter(|rect| rect.w > 0 && rect.h > 0);

        let changed = geometry != self.geometry;
        self.geometry = geometry;

        changed
    }

    /// Scale this surface's logical units have: native X11 clients count
    /// output pixels, everything else uses the output scale.
    pub fn output_scale(&self, output: crate::scale::Scale) -> crate::scale::Scale {
        if self.xnative {
            crate::scale::Scale::ONE
        } else {
            output
        }
    }

    pub fn content(&self) -> Rect {
        self.content_in(self.rect.unwrap_or_default())
    }

    /// Content area when the tile is `tile`.
    pub fn content_in(&self, tile: Rect) -> Rect {
        if self.border {
            tile.inset_by(crate::scale::border::width())
        } else {
            tile
        }
    }
}
