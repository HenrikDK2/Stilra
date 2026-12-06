use stilra_wlclient::{
    BUTTON_LEFT, BUTTON_RIGHT, KeyEvent, PointerEvent, Seat, SeatHandler,
    wayland_client::protocol::wl_surface::WlSurface,
};

use super::{Action, Editor};

impl SeatHandler for Editor {
    type Key = u32;

    fn seat(&mut self) -> &mut Seat<u32> {
        &mut self.seat
    }

    fn focus_key(&self, surface: &WlSurface) -> Option<u32> {
        self.displays.iter().find_map(|(id, _)| {
            self.displays
                .layer(id)
                .filter(|layer| layer.surface() == surface)
                .map(|_| id)
        })
    }

    fn pointer_event(&mut self, id: u32, event: PointerEvent) {
        if let Some(edit) = &mut self.typing
            && self
                .selection
                .as_ref()
                .is_some_and(|selection| selection.output == id)
            && crate::text_field::pointer(edit, &mut self.text, event)
        {
            self.change();
            return;
        }

        match event {
            PointerEvent::Enter { x, y } | PointerEvent::Move { x, y } => {
                self.motion(id, (x.floor() as i32, y.floor() as i32));
            }
            PointerEvent::Button {
                button,
                pressed,
                x,
                y,
            } => {
                let point = (x.floor() as i32, y.floor() as i32);

                match (button, pressed) {
                    (BUTTON_LEFT, true) => self.press(id, point),
                    (BUTTON_LEFT, false) => self.release(id, point),
                    (BUTTON_RIGHT, true)
                        if self
                            .toolbar(id)
                            .and_then(|toolbar| toolbar.hit(point))
                            .is_some_and(|(_, action)| action == Action::Save) =>
                    {
                        self.context = Some((id, point));
                    }

                    _ => {}
                }

                self.change();
            }
            PointerEvent::Leave => {
                self.pointer = None;
                self.change();
            }
            PointerEvent::Scroll { vertical } => {
                if let Some(picker) = &mut self.picker {
                    picker.scroll(vertical.signum() as i32);
                    self.change();
                }
            }
        }
    }

    fn key_event(&mut self, id: u32, event: KeyEvent) {
        if let Some(edit) = &mut self.typing
            && let Some(clipboard) = &mut self.text_clipboard
            && clipboard.key(&self.queue, self.seat.serial(), edit, event, true)
        {
            self.change();
            return;
        }

        self.handle_key(id, event);
    }

    fn keyboard_leave(&mut self, _: u32) {
        if let Some(edit) = &mut self.typing {
            edit.stop_caret();
            self.change();
        }
    }
}
