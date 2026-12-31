use crate::State;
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
        let shape = self
            .screens
            .iter()
            .find_map(|(id, screen)| (id == key.output).then_some(screen))
            .map_or(Shape::Default, |screen| {
                panel_input::cursor::pointer_cursor(
                    screen,
                    key.popup,
                    self.seat.position(),
                    self.live.pointer_over_action(),
                    field::editable,
                )
            });
        self.seat
            .set_pointer_cursor(self.cursor_shapes.as_ref(), &self.text_queue, shape);
    }
}
