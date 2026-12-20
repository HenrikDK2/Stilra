use stilra_wlclient::{
    BUTTON_LEFT, BUTTON_RIGHT, KeyEvent, PointerEvent, Seat, SeatHandler,
    wayland_client::protocol::wl_surface::WlSurface,
};

use super::{
    super::{Mode, Tool},
    Action, Editor, Hit, SAVE_AS, Toolbar,
};

use stilra_ui::interact::PointerHit;
use stilra_ui::widgets::{Menu, MenuAction};

impl Editor {
    pub(super) fn action_target(&self, id: u32, point: (i32, i32)) -> Option<(u32, Hit)> {
        if self.context.is_some() {
            return self.context_hit(id, point).then_some((id, Hit::SaveAsMenu));
        }

        if self.typing.is_some()
            || self
                .selection
                .as_ref()
                .is_some_and(|selection| selection.crop.dragging())
            || !self.bounds(id).is_some_and(|bounds| {
                Toolbar::may_hit(bounds, self.controls_on(id), self.mode_widths, point)
            })
        {
            return None;
        }

        self.toolbar(id)
            .and_then(|toolbar| toolbar.hit(point))
            .filter(|(_, action)| self.action_enabled(id, *action))
            .map(|(_, action)| (id, Hit::Toolbar(action)))
    }

    fn update_pointer_feedback(&mut self) {
        let hit = self
            .pointer
            .map_or(PointerHit::None, |(id, point)| self.pointer_hit(id, point));
        self.pointer_feedback
            .track(hit.action(), stilra_wlclient::monotonic_ns());
        self.seat.set_pointer_cursor(
            self.cursor_shapes.as_ref(),
            &self.queue,
            stilra_app::pointer::shape(hit),
        );
    }

    fn pointer_hit(&self, id: u32, point: (i32, i32)) -> PointerHit<(u32, Hit)> {
        let (x, y) = point;
        let text = self
            .selection
            .as_ref()
            .is_some_and(|selection| selection.output == id)
            && self
                .typing
                .as_ref()
                .is_some_and(|edit| edit.pointer_over(x, y));

        if text {
            return PointerHit::Text;
        }

        if let Some(target) = self.action_target(id, point) {
            return PointerHit::Action(target);
        }

        if self.context.is_some() || self.typing.is_some() {
            return PointerHit::None;
        }

        let selection = self
            .selection
            .as_ref()
            .filter(|selection| selection.output == id);
        let crop = selection.map(|selection| &selection.crop);

        if let Some(crop) = crop.filter(|crop| crop.dragging()) {
            return crop.pointer_hit(x, y);
        }

        if self
            .toolbar(id)
            .is_some_and(|toolbar| toolbar.covers(point))
        {
            return PointerHit::None;
        }

        if self.controls.editing() && self.tool == Tool::Select && !self.controls.cropping() {
            return crop
                .filter(|crop| self.mode == Mode::Region && crop.resize_hit(x, y))
                .map_or(PointerHit::None, |crop| crop.pointer_hit(x, y));
        }

        if self.controls.editing() && !self.controls.cropping() {
            return if self.active_crop(id).is_some_and(|rect| rect.contains(x, y)) {
                PointerHit::Crosshair
            } else {
                PointerHit::None
            };
        }

        if self.mode == Mode::Region || self.controls.cropping() {
            return crop.map_or(PointerHit::Crosshair, |crop| crop.pointer_hit(x, y));
        }

        PointerHit::None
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
        if !self.lifecycle.accepts_input() {
            return;
        }

        if let Some(edit) = &mut self.typing
            && self
                .selection
                .as_ref()
                .is_some_and(|selection| selection.output == id)
            && stilra_app::text_field::pointer(edit, &mut self.text, event)
            && !matches!(event, PointerEvent::Leave)
        {
            let (x, y) = self.seat.position();
            self.pointer = Some((id, (x.floor() as i32, y.floor() as i32)));
            self.change_output(id);
            self.update_pointer_feedback();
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
                            self.pointer_feedback.press(None);
                        }
                    }

                    _ => {}
                }

                self.change();
            }
            PointerEvent::Leave => {
                if let Some((old_id, _)) = self.pointer.take() {
                    self.change_output(old_id);
                }
                self.update_pointer_feedback();
                return;
            }
            PointerEvent::Scroll { .. } | PointerEvent::Pinch { .. } => {}
        }

        self.update_pointer_feedback();
    }

    fn key_event(&mut self, id: u32, event: KeyEvent) {
        self.lifecycle.wait_key(event.key);
        if !self.lifecycle.accepts_input() {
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
            self.pointer_feedback.press(None);
            self.update_pointer_feedback();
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
        self.update_pointer_feedback();
    }

    fn keyboard_leave(&mut self, _: u32) {
        if let Some(edit) = &mut self.typing {
            edit.stop_caret();
            self.change();
        }
    }
}
