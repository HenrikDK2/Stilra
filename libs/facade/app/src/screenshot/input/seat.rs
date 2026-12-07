use stilra_wlclient::{
    BUTTON_LEFT, BUTTON_RIGHT, KeyEvent, PointerEvent, Seat, SeatHandler,
    cursor_shapes::wp_cursor_shape_device_v1::Shape,
    wayland_client::protocol::wl_surface::WlSurface,
};

use super::{Action, Editor, SAVE_AS, Toolbar};
use stilra_ui::widgets::{Menu, MenuAction};

impl Editor {
    fn toolbar_cursor(&mut self) {
        let toolbar_active = self.context.is_none() && self.typing.is_none();
        let target = self
            .pointer
            .filter(|_| toolbar_active)
            .and_then(|(id, point)| {
                if !self.bounds(id).is_some_and(|bounds| {
                    Toolbar::may_hit(bounds, self.controls_on(id), self.mode_widths, point)
                }) {
                    return None;
                }

                self.toolbar(id)
                    .and_then(|toolbar| toolbar.hit(point))
                    .filter(|(_, action)| self.action_enabled(id, *action))
                    .map(|(_, action)| (id, action))
            });
        self.pointer_feedback.update(
            target,
            target.is_some() && self.pressed == target,
            stilra_wlclient::monotonic_ns(),
        );

        let dialog_action = self.pointer.is_some_and(|(id, point)| {
            if let Some((output, menu)) = self.context {
                let mut view = Menu::default();
                view.hover_popup(menu, Some(point), 1, |_| SAVE_AS);
                return id == output && view.hovered_action().is_some();
            }

            false
        });

        let shape = if target.is_some() || dialog_action {
            Shape::Pointer
        } else {
            Shape::Default
        };

        if self.pointer_shape != Some(shape) {
            self.pointer_shape = Some(shape);
            self.seat
                .set_pointer_cursor(self.cursor_shapes.as_ref(), &self.queue, shape);
        }
    }
}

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
        if self.destination_pending.is_some() {
            return;
        }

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
                        if self.files.is_some()
                            && self
                                .toolbar(id)
                                .and_then(|toolbar| toolbar.hit(point))
                                .is_some_and(|(_, action)| action == Action::Save) =>
                    {
                        if let Some((_, display)) =
                            self.displays.iter().find(|(output, _)| *output == id)
                        {
                            let size =
                                Menu::popup_size(&mut self.text, display.scale, 1, |_| SAVE_AS);
                            self.context =
                                Some((id, Menu::place_popup(display.bounds, point, size)));
                        }
                    }

                    _ => {}
                }

                self.change();
            }
            PointerEvent::Leave => {
                self.pointer = None;
                self.pressed = None;
                self.pointer_shape = None;
                self.pointer_feedback
                    .update(None, false, stilra_wlclient::monotonic_ns());
                self.change();
                return;
            }
            PointerEvent::Scroll { .. } => {}
        }

        self.toolbar_cursor();
    }

    fn key_event(&mut self, id: u32, event: KeyEvent) {
        if self.destination_pending.is_some() {
            return;
        }

        if let Some((_, menu)) = self.context {
            match Menu::default().key_popup(menu, event.key, 1, |_| SAVE_AS) {
                MenuAction::Activate(_) => {
                    self.context = None;
                    self.action(Action::SaveAs);
                }
                MenuAction::Close => self.context = None,
                _ => return,
            }

            self.change();
            self.toolbar_cursor();
            return;
        }

        if let Some(edit) = &mut self.typing
            && let Some(clipboard) = &mut self.text_clipboard
            && clipboard.key(&self.queue, self.seat.serial(), edit, event, true)
        {
            self.change();
            return;
        }

        self.handle_key(id, event);
        self.toolbar_cursor();
    }

    fn keyboard_leave(&mut self, _: u32) {
        if let Some(edit) = &mut self.typing {
            edit.stop_caret();
            self.change();
        }
    }
}
