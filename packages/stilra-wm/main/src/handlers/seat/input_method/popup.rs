//! `zwp_input_popup_surface_v2`: the candidate window of the input method. It shows next to
//! the text field's cursor rectangle while the input method is active, below it when there
//! is room, else above it, and always inside the output.

use super::*;
use crate::handlers::cleanup::LifecycleCleanupState as _;
use crate::handlers::role::RoleState as _;
use crate::input::pointer::hit::PointerHitState as _;
use crate::state::access::AccessState as _;
use crate::window_management::lifecycle::LifecycleState as _;
use wm_core::layout::Rect;

use wm_capture::policy::access::can_use_method;
use wm_shell_model::input_method::PopupRole;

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

/// Behaviour of [`State`] for this module.
pub(crate) trait InputMethodPopupState: Sized {
    fn ime_popup(
        &mut self,
        init: &mut DataInit<'_, Self>,
        method: &method_object::ZwpInputMethodV2,
        id: New<popup_object::ZwpInputPopupSurfaceV2>,
        surface: wl_surface::WlSurface,
    );

    /// Places every popup by the active text field's cursor, or hides it.
    fn position_input_popups(&mut self);
}

impl InputMethodPopupState for State {
    fn ime_popup(
        &mut self,
        init: &mut DataInit<'_, Self>,
        method: &method_object::ZwpInputMethodV2,
        id: New<popup_object::ZwpInputPopupSurfaceV2>,
        surface: wl_surface::WlSurface,
    ) {
        let role = init.init(id, Data(()));

        if self.role_taken(&surface) {
            role.post_error(0u32, "surface already has a role");
            return;
        }

        let Some(target) = self.reset_for_role(&surface) else {
            role.post_error(0u32, "missing surface");
            return;
        };

        // Popups draw above windows and layer surfaces.
        target.order.layer = 2;
        target.popups.input_method = Some(PopupRole {
            method: method.clone(),
            role,
            sent: None,
        });
    }

    /// Places every popup by the active text field's cursor, or hides it.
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

tracked_requests!(popup_object::ZwpInputPopupSurfaceV2);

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
