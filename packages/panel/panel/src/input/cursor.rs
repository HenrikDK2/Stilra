use crate::{State, drawer::Zone, popup::Detail, widgets::Kind};
use stilra_wlclient::{
    PointerEvent,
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
    pub(super) fn update_pointer_cursor(&mut self, key: SurfaceKey, event: PointerEvent) {
        if matches!(event, PointerEvent::Leave) {
            return;
        }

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

        let action = if key.popup {
            match screen.popup.as_ref().map(|popup| popup.detail) {
                Some(Detail::Live) => self.live.pointer_over_action(),
                Some(Detail::Calendar) => screen.calendar.hover.is_some(),
                Some(Detail::Previews(_)) => screen.preview_pointer_over_action(),
                _ => screen
                    .app_menu
                    .as_ref()
                    .is_some_and(|menu| menu.hit().is_some()),
            }
        } else if screen.app_menu.is_some() {
            false
        } else if screen
            .options
            .reply
            .as_ref()
            .is_some_and(|(prompt, edit)| field::editable(prompt) && edit.pointer_over(x, y))
        {
            return Shape::Text;
        } else if screen.slider_drag.is_some()
            || screen
                .drawer_click
                .is_some_and(|hit| matches!(hit.zone, Zone::Track(_)))
        {
            return Shape::EwResize;
        } else if screen.card_hit.is_some() || screen.drawer_click.is_some() {
            true
        } else {
            screen
                .rail
                .as_ref()
                .and_then(|rail| rail.hit(x, y).map(|index| rail.widgets[index].kind))
                .is_some_and(|kind| !matches!(kind, Kind::Hidden))
        };

        if action {
            Shape::Pointer
        } else {
            Shape::Default
        }
    }
}
