use stilra_wlclient::{
    BUTTON_LEFT, BUTTON_RIGHT, KeyEvent, PointerEvent, Seat, SeatHandler,
    wayland_client::protocol::wl_surface::WlSurface,
};

use super::{Action, Editor, SAVE_AS};
use stilra_ui::widgets::{Menu, MenuAction};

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
    }

    fn keyboard_leave(&mut self, _: u32) {
        if let Some(edit) = &mut self.typing {
            edit.stop_caret();
            self.change();
        }
    }
}
