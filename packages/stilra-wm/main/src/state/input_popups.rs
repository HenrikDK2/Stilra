//! Where the input method's candidate popups show.

use crate::state::State;
use crate::state::contracts::InputMethodPopupState;
use wm_capture::policy::access::can_use_method;
use wm_core::layout::Rect;
use wm_focus::hit::PointerHitState as _;

/// Top left of a popup of `size` for the cursor rectangle `cursor`, inside `bounds`.
fn place(cursor: Rect, size: (i32, i32), bounds: Rect) -> Rect {
    let below = i64::from(cursor.y) + i64::from(cursor.h);
    let fits_below = below + i64::from(size.1) <= i64::from(bounds.y) + i64::from(bounds.h);
    let fits_above = i64::from(cursor.y) - i64::from(size.1) >= i64::from(bounds.y);

    let y = if fits_below || !fits_above {
        below
    } else {
        i64::from(cursor.y) - i64::from(size.1)
    }
    .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;

    let right_edge =
        (i64::from(bounds.x) + i64::from(bounds.w) - i64::from(size.0)).max(i64::from(bounds.x));
    let x = i64::from(cursor.x).clamp(i64::from(bounds.x), right_edge) as i32;

    Rect::new(x, y, size.0, size.1)
}

impl InputMethodPopupState for State {
    /// Places every popup by the active text field's cursor, or hides it.
    #[inline]
    fn position_input_popups(&mut self) {
        self.invalidate_hit_cache();
        let bounds = self.bounds();
        let cursor = self.ime.cursor().and_then(|(surface, rectangle)| {
            let field = self
                .surfaces
                .iter()
                .find(|s| s.obj == *surface && s.rect.is_some())?;
            let origin = field.buffer_rect();
            let (x, y, w, h) = field.scale.rect_to_physical(rectangle.into());

            Some(Rect::new(
                origin.x.saturating_add(x),
                origin.y.saturating_add(y),
                w,
                h,
            ))
        });

        for s in &mut self.surfaces {
            let Some(popup) = &mut s.popups.input_method else {
                continue;
            };

            let size = (s.image.w, s.image.h);
            let visible = s.mapped
                && size.0 > 0
                && size.1 > 0
                && self.ime.is_method(&popup.method)
                && can_use_method(&popup.method);
            let rect = cursor
                .filter(|_| visible)
                .map(|cursor| (cursor, place(cursor, size, bounds)));

            if s.rect != rect.map(|(_, popup)| popup) {
                if let Some(old) = s.rect {
                    self.dirty.add(old);
                }

                if let Some((_, new)) = rect {
                    self.dirty.add(new);
                }

                s.rect = rect.map(|(_, popup)| popup);
            }

            let Some((cursor, placed)) = rect else {
                continue;
            };

            let local = s.scale.rect_to_logical((
                cursor.x.saturating_sub(placed.x),
                cursor.y.saturating_sub(placed.y),
                cursor.w,
                cursor.h,
            ));

            if popup.sent != Some(local.into()) {
                popup.sent = Some(local.into());
                popup
                    .role
                    .text_input_rectangle(local.0, local.1, local.2, local.3);
            }
        }
    }
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn place_handles_extreme_cursor_coordinates_without_overflow() {
    let bounds = Rect::new(0, 0, 1920, 1080);
    let placed = place(Rect::new(i32::MAX, i32::MAX, 100, 100), (200, 100), bounds);
    assert_eq!(placed.x, 1720);
    assert_eq!(placed.w, 200);
    assert_eq!(placed.h, 100);

    let placed_min = place(Rect::new(i32::MIN, i32::MIN, 10, 10), (200, 100), bounds);
    assert_eq!(placed_min.x, 0);
}
