use crate::{State, dashboard::popup::Detail};
use stilra_ui::interact::{PointerHit, ResizeCursor};
use stilra_wlclient::{
    cursor_shapes::{
        wp_cursor_shape_device_v1::{Shape, WpCursorShapeDeviceV1},
        wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
    },
    wayland_client::delegate_noop,
};

use super::{SurfaceKey, field};

delegate_noop!(State: ignore WpCursorShapeManagerV1);
delegate_noop!(State: ignore WpCursorShapeDeviceV1);

impl State {
    pub(crate) fn update_pointer_cursor(&mut self, key: SurfaceKey) {
        let shape = self.pointer_cursor(key);
        self.seat
            .set_pointer_cursor(self.cursor_shapes.as_ref(), &self.text_queue, shape);
    }

    fn pointer_cursor(&self, key: SurfaceKey) -> Shape {
        let Some(screen) = self
            .screens
            .iter()
            .find_map(|(id, screen)| (id == key.output).then_some(screen))
        else {
            return Shape::Default;
        };
        let (x, y) = self.seat.position();
        let (x, y) = (x.floor() as i32, y.floor() as i32);

        let hit = if key.popup {
            let Some(popup) = screen.popup.as_ref() else {
                return Shape::Default;
            };

            let action = match popup.detail {
                Detail::ZeroTier => screen.zerotier.view.hovering(),
                Detail::Live => self.live.pointer_over_action(),
                Detail::Calendar => screen
                    .calendar
                    .hit(
                        popup.bounds(),
                        popup.revealed_position(Some(self.seat.position())),
                    )
                    .action()
                    .is_some(),
                Detail::Previews(_) => screen.preview_pointer_over_action(),
                Detail::AppMenu(_) => screen
                    .app_menu
                    .as_ref()
                    .is_some_and(|menu| menu.hit().is_some()),
                _ => false,
            };

            if action {
                PointerHit::Action(())
            } else {
                PointerHit::None
            }
        } else if screen.app_menu.is_some() {
            PointerHit::None
        } else if screen.playback.drag.is_some()
            || screen.drawer_input.slider_drag.is_some()
            || screen.drawer_input.card_drag.is_some()
        {
            PointerHit::Resize(ResizeCursor::Horizontal)
        } else if screen
            .options
            .reply
            .as_ref()
            .is_some_and(|(prompt, edit)| field::editable(prompt) && edit.pointer_over(x, y))
        {
            PointerHit::Text
        } else if let Some(hit) = screen.drawer_input.card_hit {
            return stilra_app::pointer::shape(hit.pointer_hit());
        } else if let Some(hit) = screen.drawer_input.hit {
            return stilra_app::pointer::shape(hit.pointer_hit());
        } else if let Some(rail) = &screen.rail {
            return stilra_app::pointer::shape(rail.pointer_hit(x, y));
        } else {
            PointerHit::None
        };

        stilra_app::pointer::shape(hit)
    }
}
