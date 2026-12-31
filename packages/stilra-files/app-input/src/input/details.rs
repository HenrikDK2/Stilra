use files_core::Column;
use stilra_app::{
    ui::widgets::ColumnDrag,
    wl::{BUTTON_LEFT, PointerEvent, cursor_shapes::wp_cursor_shape_device_v1::Shape},
};

use files_app_state::{App, Host, input::DetailsGesture as Gesture};
use files_dialogs::layout::details_layout;
use files_view::list::COLUMNS;

use super::pointer::PointerImpl;

pub trait DetailsInputImpl {
    fn details_enabled(&self) -> bool;
    fn heading_at(&self, x: i32, y: i32) -> Option<Column>;
    fn details_cursor(&self, x: f64, y: f64) -> Option<Shape>;
    fn divider_hover(&self, point: Option<(f64, f64)>) -> Option<usize>;
    fn cancel_details_gesture(&mut self);
    fn details_pointer(&mut self, event: PointerEvent) -> bool;
    fn active_details_pointer(&mut self, gesture: Gesture, event: PointerEvent);
    fn resize_details(&mut self, drag: ColumnDrag<4>, x: f64);
}

impl<D: Host> DetailsInputImpl for App<D> {
    fn details_enabled(&self) -> bool {
        !self.settings.grid.active
            && self.menu.is_none()
            && self.pending_menu.is_none()
            && !self.modal_open()
            && !self.ops.overlays_list()
    }

    fn heading_at(&self, x: i32, y: i32) -> Option<Column> {
        COLUMNS
            .into_iter()
            .zip(self.layout.fields(self.layout.columns))
            .find_map(|((column, _), area)| area.contains(x, y).then_some(column))
    }

    fn details_cursor(&self, x: f64, y: f64) -> Option<Shape> {
        if !self.details_enabled() {
            return None;
        }

        if matches!(self.input.details_gesture, Some(Gesture::Resize(_)))
            || self
                .layout
                .details
                .grab(self.layout.columns, x, y.floor() as i32)
                .is_some()
        {
            return Some(Shape::EwResize);
        }

        self.heading_at(x.floor() as i32, y.floor() as i32)
            .map(|_| Shape::Pointer)
    }

    /// The divider to highlight: the dragged one, else the one under the pointer.
    fn divider_hover(&self, point: Option<(f64, f64)>) -> Option<usize> {
        if !self.details_enabled() {
            return None;
        }

        if let Some(Gesture::Resize(drag)) = &self.input.details_gesture {
            return Some(drag.index());
        }

        let (x, y) = point?;

        self.layout
            .details
            .divider_at(self.layout.columns, x, y.floor() as i32)
    }

    fn cancel_details_gesture(&mut self) {
        if self.input.details_gesture.is_some() {
            self.input.details_gesture = Some(Gesture::Cancelled);
        }
    }

    fn details_pointer(&mut self, event: PointerEvent) -> bool {
        if let Some(gesture) = self.input.details_gesture.take() {
            self.active_details_pointer(gesture, event);
            return true;
        }

        let PointerEvent::Button {
            button: BUTTON_LEFT,
            pressed: true,
            x,
            y,
        } = event
        else {
            return false;
        };

        if !self.details_enabled() {
            return false;
        }

        self.input.details_gesture = self
            .layout
            .details
            .grab(self.layout.columns, x, y.floor() as i32)
            .map(Gesture::Resize)
            .or_else(|| {
                self.heading_at(x.floor() as i32, y.floor() as i32)
                    .map(Gesture::Sort)
            });

        if self.input.details_gesture.is_some() {
            self.input.last_click = None;
            self.input.header_click = None;
            self.hover(None);
        }

        self.input.details_gesture.is_some()
    }

    fn active_details_pointer(&mut self, gesture: Gesture, event: PointerEvent) {
        match event {
            PointerEvent::Leave => self.hover(None),
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed: false,
                x,
                y,
            } => {
                if self.details_enabled() {
                    match gesture {
                        Gesture::Resize(drag) => self.resize_details(drag, x),
                        Gesture::Sort(column) => {
                            let heading = self.heading_at(x.floor() as i32, y.floor() as i32);

                            if heading == Some(column)
                                && self.details_cursor(x, y) == Some(Shape::Pointer)
                            {
                                self.sort_by(column);
                            }
                        }

                        _ => {}
                    }
                }

                self.input.at = (x as i32, y as i32);
                self.hover(self.list.hit(self.layout, x as i32, y as i32));
            }
            PointerEvent::Move { x, y } if self.details_enabled() => {
                self.input.at = (x as i32, y as i32);

                if let Gesture::Resize(drag) = gesture {
                    self.resize_details(drag, x);
                }

                self.input.details_gesture = Some(gesture);
            }
            _ => self.input.details_gesture = Some(gesture),
        }
    }

    fn resize_details(&mut self, drag: ColumnDrag<4>, x: f64) {
        let widths = drag.widths(x);

        if widths == self.layout.details.widths() {
            return;
        }

        self.settings.details_widths = Some(widths);
        self.instance.remember_details_widths(widths);
        self.layout.details = details_layout(self.layout.items, self.details.widths, Some(widths));

        if let Some(viewport) = &mut self.window.viewport {
            viewport.invalidate();
        }

        self.damage.add(self.layout.columns);
        self.damage.add(self.layout.items);
    }
}
