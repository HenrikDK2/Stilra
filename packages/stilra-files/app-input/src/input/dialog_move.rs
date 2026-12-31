//! Move only the topmost card. Its scrim and the window stay in place.
use files_app_state::{
    App, Host,
    input::{DialogMovement as Movement, DialogOwner as Owner},
};
use stilra_app::{
    ui::{
        Rect,
        widgets::{Modal, ModalDrag},
    },
    wl::{BUTTON_LEFT, PointerEvent, cursor_shapes::wp_cursor_shape_device_v1::Shape},
};

pub trait DialogMoveImpl {
    fn centered_dialog(&mut self) -> Option<(Owner, (Rect, Rect))>;
    fn place_dialog(&mut self);
    fn modal_cursor(&self) -> Option<Shape>;
    fn stop_dialog_move(&mut self);
    fn dialog_move(&mut self, event: PointerEvent) -> bool;
}

impl<D: Host> DialogMoveImpl for App<D> {
    fn centered_dialog(&mut self) -> Option<(Owner, (Rect, Rect))> {
        let mut layout = self.layout;
        layout.dialog = layout.full;
        if let Some(area) = self.network.drag_area(&mut self.text, layout.full) {
            return Some((Owner::Network, area));
        }
        if let Some(area) = self
            .picker
            .as_ref()
            .and_then(|picker| picker.drag_area(&mut self.text, layout.full))
        {
            return Some((Owner::Picker, area));
        }
        if let Some(area) = self.flash.drag_area(layout) {
            return Some((Owner::Flash, area));
        }
        if let Some(area) = self.ops.archive_drag_area(layout) {
            return Some((Owner::Archive, area));
        }
        let card = self.ops.dialog_card(layout, &mut self.text)?;
        Some((Owner::Sheet, (card, Modal::drag_heading(card))))
    }

    fn place_dialog(&mut self) {
        let Some((owner, (card, heading))) = self.centered_dialog() else {
            self.input.dialog = Movement::default();
            self.layout.dialog = self.layout.full;
            return;
        };
        let movement = &mut self.input.dialog;
        if movement.owner != Some(owner) {
            movement.owner = Some(owner);
            movement.drag = ModalDrag::default();
        }
        movement.card = card;
        movement.heading = heading;
        self.layout.dialog = movement.drag.place(self.layout.full, card);
    }

    fn modal_cursor(&self) -> Option<Shape> {
        let movement = &self.input.dialog;
        if movement.drag.active() {
            return Some(Shape::Grabbing);
        }
        let (x, y) = self.seat.position();
        movement
            .drag
            .translated(movement.heading)
            .contains(x as i32, y as i32)
            .then_some(Shape::Grab)
    }

    fn stop_dialog_move(&mut self) {
        self.input.dialog.drag.end();
    }

    fn dialog_move(&mut self, event: PointerEvent) -> bool {
        let movement = &mut self.input.dialog;
        let point = event.position().map(|(x, y)| (x as i32, y as i32));
        if !movement.drag.active() {
            if !matches!(
                event,
                PointerEvent::Button {
                    button: BUTTON_LEFT,
                    pressed: true,
                    ..
                }
            ) || !point.is_some_and(|at| movement.drag.begin(movement.heading, at))
            {
                return false;
            }
            self.seat.set_pointer_cursor(
                self.window.cursor_shapes.as_ref(),
                &self.window.shell.queue,
                Shape::Grabbing,
            );
        }
        if let Some(at) = point {
            self.input.at = at;
            movement.drag.motion(at);
            let area = movement.drag.place(self.layout.full, movement.card);
            if self.layout.dialog != area {
                self.layout.dialog = area;
                if let Some(picker) = &self.picker {
                    picker.reset_replace_hit();
                }
                if movement.owner == Some(Owner::Sheet) {
                    self.window.dialog_card = Some(movement.drag.translated(movement.card));
                }
                self.damage.add(self.layout.full);
            }
        }
        match event {
            PointerEvent::Leave => self.stop_dialog_move(),
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed: false,
                ..
            } => {
                self.stop_dialog_move();
                self.refresh_main_feedback();
            }
            _ => {}
        }
        true
    }
}
