//! Where the source of a share stream lands in its buffer slots.

use wm_core_api::layout::Rect;

/// Placement of source pixels inside a slot.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    /// Area of the frame shown, buffer pixels.
    pub source: Rect,
    /// Where the (possibly scaled) content lands in the slot.
    pub content: Rect,
}

impl Placement {
    /// The slot pixels that `rect` of the frame changes.
    pub fn project(&self, rect: Rect) -> Option<Rect> {
        let visible = rect.clip(self.source);

        if visible.w <= 0 || visible.h <= 0 {
            return None;
        }

        let (source, content) = (self.source, self.content);
        // Scale an offset from source to content pixels; edges round outward.
        let scale = |offset: i32, origin: i32, from: i32, to: i32, round_up: bool| {
            let value = i64::from(offset) * i64::from(to);
            let divisor = i64::from(from.max(1));

            let scaled = if round_up {
                (value + divisor - 1) / divisor
            } else {
                value / divisor
            };

            scaled as i32 + origin
        };

        let left = scale(visible.x - source.x, content.x, source.w, content.w, false);
        let top = scale(visible.y - source.y, content.y, source.h, content.h, false);
        let right = scale(
            visible.x + visible.w - source.x,
            content.x,
            source.w,
            content.w,
            true,
        );
        let bottom = scale(
            visible.y + visible.h - source.y,
            content.y,
            source.h,
            content.h,
            true,
        );

        Some(Rect::new(left, top, right - left, bottom - top))
    }
}
