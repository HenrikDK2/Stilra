use stilra_app::wl::{BUTTON_LEFT, PointerEvent, cursor_shapes::wp_cursor_shape_device_v1::Shape};

use super::super::{App, sidebar};

/// Pointer reach on each side of the sidebar edge, in logical pixels.
const GRIP_RADIUS: i32 = 4;

impl App {
    fn sidebar_grip_enabled(&self) -> bool {
        self.menu.is_none()
            && self.pending_menu.is_none()
            && !self.modal_open()
            && !self.ops.overlays_list()
    }

    fn sidebar_grip_at(&self, x: f64, y: f64) -> bool {
        let edge = self.layout.sidebar.right();
        let (x, y) = (x.floor() as i32, y.floor() as i32);

        self.sidebar_grip_enabled()
            && (edge - GRIP_RADIUS..edge + GRIP_RADIUS).contains(&x)
            && (self.layout.sidebar.y..self.layout.sidebar.bottom()).contains(&y)
    }

    /// Widest sidebar that keeps the file list usable in the current window.
    pub(in crate::app) fn sidebar_edge(&self) -> i32 {
        let room = self.view_size.width as i32 - sidebar::LIST_MIN;

        self.sidebar
            .width
            .min(room)
            .clamp(*sidebar::WIDTHS.start(), *sidebar::WIDTHS.end())
    }

    pub(in crate::app) fn sidebar_grip_cursor(&self, x: f64, y: f64) -> Option<Shape> {
        (self.input.sidebar_drag.is_some() || self.sidebar_grip_at(x, y)).then_some(Shape::EwResize)
    }

    pub(super) fn sidebar_grip_pointer(&mut self, event: PointerEvent) -> bool {
        if let Some(offset) = self.input.sidebar_drag {
            match event {
                PointerEvent::Move { x, .. } => self.resize_sidebar(x + offset),
                PointerEvent::Leave => self.input.sidebar_drag = None,
                PointerEvent::Button {
                    button: BUTTON_LEFT,
                    pressed: false,
                    x,
                    ..
                } => {
                    self.resize_sidebar(x + offset);
                    self.input.sidebar_drag = None;
                }
                _ => {}
            }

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

        if !self.sidebar_grip_at(x, y) {
            return false;
        }

        self.input.sidebar_drag = Some(f64::from(self.layout.sidebar.right()) - x);
        self.input.last_click = None;
        self.input.header_click = None;
        self.hover(None);

        true
    }

    fn resize_sidebar(&mut self, edge: f64) {
        let room = self.view_size.width as i32 - sidebar::LIST_MIN;
        let width = (edge.round() as i32).clamp(
            *sidebar::WIDTHS.start(),
            room.clamp(*sidebar::WIDTHS.start(), *sidebar::WIDTHS.end()),
        );

        if width == self.sidebar.width {
            return;
        }

        self.sidebar.width = width;
        self.settings.sidebar_width = Some(width);
        self.instance.remember_sidebar_width(width);
        self.relayout();
    }
}
