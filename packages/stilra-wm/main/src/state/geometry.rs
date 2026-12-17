//! Where a surface's content and buffer sit on the output.

use super::Surface;
use wm_core::layout::Rect;

#[cfg(feature = "unit-tests")]
mod tests;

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
        let origin = |position, size, offset, extent, anchored| {
            let mut value = i64::from(position) - i64::from(offset);
            if anchored {
                value += i64::from(size) - i64::from(extent);
            }
            value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
        };

        let x = origin(
            content.x,
            content.w,
            geometry.x,
            geometry.w,
            self.border && self.anchor_buffer.0,
        );
        let y = origin(
            content.y,
            content.h,
            geometry.y,
            geometry.h,
            self.border && self.anchor_buffer.1,
        );

        Rect::new(x, y, self.image_w, self.image_h)
    }

    /// Sets `geometry` from the committed logical window geometry at the
    /// surface scale, clamped to the image. Returns whether it changed.
    pub fn refresh_geometry(&mut self) -> bool {
        let scale = self.scale;
        let image = Rect::new(0, 0, self.image_w, self.image_h);

        // X11 clients state their shadow as `_GTK_FRAME_EXTENTS`; the
        // window geometry is the image minus those margins.
        let extents_geometry = self.x.extents.map(|[left, right, top, bottom]| {
            let [left, right, top, bottom] =
                [left, right, top, bottom].map(|extent| scale.to_physical(extent));

            (
                left,
                top,
                self.image_w.saturating_sub(left).saturating_sub(right),
                self.image_h.saturating_sub(top).saturating_sub(bottom),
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

    /// Reserved outline width at this output's scale. Handles overlay the content.
    pub fn border_width(&self) -> i32 {
        if self.handle_style {
            0
        } else {
            self.decoration_stroke_width()
        }
    }

    /// Physical stroke thickness shared by outlines and overlay handles.
    pub(crate) fn decoration_stroke_width(&self) -> i32 {
        crate::scale::border::width(self.decoration_scale)
    }

    pub fn content(&self) -> Rect {
        self.content_in(self.rect.unwrap_or_default())
    }

    /// Content area when the tile is `tile`.
    pub fn content_in(&self, tile: Rect) -> Rect {
        if self.border {
            tile.inset_by(self.border_width())
        } else {
            tile
        }
    }
}
