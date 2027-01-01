//! Where a surface's content and buffer sit on the output.

use super::Surface;
use wm_core_api::layout::Rect;

impl Surface {
    pub fn buffer_rect(&self) -> Rect {
        self.buffer_rect_in(self.content())
    }

    /// Size of the shown image. While a scaled buffer is being imported, `image.w` and
    /// `image.h` still hold the buffer's own size.
    pub fn physical_size(&self) -> (i32, i32) {
        match self.scaling.placement.filter(|_| self.scaling.resample) {
            Some(placement) => placement.physical,
            None => (self.image.w, self.image.h),
        }
    }

    /// Window geometry inside the image: what layout, borders and focus
    /// treat as the window. CSD shadows lie outside it.
    pub fn geometry_rect(&self) -> Rect {
        self.content.pixels.unwrap_or_else(|| {
            let (width, height) = self.physical_size();
            Rect::new(0, 0, width, height)
        })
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
            self.decoration.border && self.window.anchor_buffer.0,
        );
        let y = origin(
            content.y,
            content.h,
            geometry.y,
            geometry.h,
            self.decoration.border && self.window.anchor_buffer.1,
        );

        let (width, height) = self.physical_size();

        Rect::new(x, y, width, height)
    }

    /// Sets `geometry` from the committed logical window geometry at the
    /// surface scale, clamped to the image. Returns whether it changed.
    pub fn refresh_geometry(&mut self) -> bool {
        let scale = self.scale;
        let (width, height) = self.physical_size();
        let image = Rect::new(0, 0, width, height);

        // X11 clients state their shadow as `_GTK_FRAME_EXTENTS`; the
        // window geometry is the image minus those margins.
        let extents_geometry = self.x.extents.map(|[left, right, top, bottom]| {
            let [left, right, top, bottom] =
                [left, right, top, bottom].map(|extent| scale.to_physical(extent));

            (
                left,
                top,
                width.saturating_sub(left).saturating_sub(right),
                height.saturating_sub(top).saturating_sub(bottom),
            )
        });

        let geometry = self
            .content
            .committed
            .map(|r| scale.rect_to_physical((r.x, r.y, r.w, r.h)))
            .or(extents_geometry)
            .map(|(x, y, w, h)| Rect::new(x, y, w, h).clip(image))
            .filter(|rect| rect.w > 0 && rect.h > 0);

        let changed = geometry != self.content.pixels;
        self.content.pixels = geometry;

        changed
    }

    /// Window id when this surface is a toplevel a hover may focus. Popups,
    /// layer surfaces and X11 override-redirect windows are not.
    #[inline]
    pub fn focusable_window(&self) -> Option<u32> {
        let is_window =
            self.window.toplevel.is_some() || self.x.window.is_some() && !self.x.floating;

        is_window.then_some(self.id)
    }

    /// Reserved outline width at this output's scale. Handles overlay the content.
    pub fn border_width(&self) -> i32 {
        if self.decoration.indicator.handle {
            0
        } else {
            self.decoration_stroke_width()
        }
    }

    /// Physical stroke thickness shared by outlines and overlay handles.
    pub fn decoration_stroke_width(&self) -> i32 {
        wm_output::scale::border::width(self.decoration.scale)
    }

    pub fn content(&self) -> Rect {
        self.content_in(self.rect.unwrap_or_default())
    }

    /// Content area when the tile is `tile`.
    pub fn content_in(&self, tile: Rect) -> Rect {
        if self.decoration.border {
            tile.inset_by(self.border_width())
        } else {
            tile
        }
    }
}
