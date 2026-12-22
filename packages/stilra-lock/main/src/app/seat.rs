//! Wayland seat events for the lock screen.

use super::{App, Stage};
use stilra_app::{pointer, ui::interact::PointerHit};
use stilra_wlclient::{
    KeyEvent, KeyMods, OutputId, PointerEvent, Seat, SeatHandler,
    cursor_shapes::{
        wp_cursor_shape_device_v1::WpCursorShapeDeviceV1,
        wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
    },
    wayland_client::{delegate_noop, protocol::wl_surface::WlSurface},
};

delegate_noop!(App: ignore WpCursorShapeManagerV1);
delegate_noop!(App: ignore WpCursorShapeDeviceV1);

impl SeatHandler for App {
    type Key = OutputId;

    fn seat(&mut self) -> &mut Seat<OutputId> {
        &mut self.seat
    }

    fn focus_key(&self, surface: &WlSurface) -> Option<OutputId> {
        self.screens.hit(surface)
    }

    fn key_event(&mut self, _: OutputId, event: KeyEvent) {
        self.type_key(event);
    }

    fn modifiers_changed(&mut self, _: OutputId, mods: KeyMods) {
        if self.caps != mods.caps() {
            self.caps = mods.caps();
            self.redraw();
        }
    }

    fn pointer_event(&mut self, output: OutputId, event: PointerEvent) {
        let editable = self.stage == Stage::Ready
            && self.seat.keyboard_focus().is_some()
            && self.screens.content() == Some(output);

        if editable && self.painting.text_pointer(&mut self.secret, event) {
            self.redraw();
        }

        if matches!(event, PointerEvent::Leave) {
            return;
        }

        let (x, y) = self.seat.position();

        let hit = if editable && self.secret.pointer_over(x as i32, y as i32) {
            PointerHit::<()>::Text
        } else {
            PointerHit::None
        };
        self.seat.set_pointer_cursor(
            self.cursor_shapes.as_ref(),
            &self.queue,
            pointer::shape(hit),
        );
    }

    fn keyboard_leave(&mut self, _: OutputId) {
        self.secret.stop_caret();
        self.redraw();
    }
}
