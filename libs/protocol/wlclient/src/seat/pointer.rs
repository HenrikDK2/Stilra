//! `wl_pointer` events to [`PointerEvent`]s.

use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum,
    protocol::wl_pointer::{self, WlPointer},
};

use super::{PointerEvent, Seat, SeatHandler};

impl<D> Dispatch<WlPointer, (), D> for Seat<D::Key>
where
    D: SeatHandler + Dispatch<WlPointer, ()>,
{
    fn event(
        app: &mut D,
        _: &WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
        match event {
            wl_pointer::Event::Enter {
                surface,
                serial,
                surface_x: x,
                surface_y: y,
            } => {
                let key = app.focus_key(&surface);
                let seat = app.seat();

                seat.pointer_focus = key;
                seat.pointer_enter = serial;
                seat.cursor_shape = None;
                seat.position = (x, y);

                if let Some(key) = key {
                    app.pointer_event(key, PointerEvent::Enter { x, y });
                }
            }
            wl_pointer::Event::Leave { .. } => {
                if let Some(key) = app.seat().pointer_focus {
                    app.pointer_event(key, PointerEvent::Leave);
                }

                app.seat().pointer_focus = None;
            }
            wl_pointer::Event::Motion {
                surface_x: x,
                surface_y: y,
                ..
            } => {
                app.seat().position = (x, y);

                if let Some(key) = app.seat().pointer_focus {
                    app.pointer_event(key, PointerEvent::Move { x, y });
                }
            }
            wl_pointer::Event::Button {
                serial,
                time,
                button,
                state: WEnum::Value(state),
            } => {
                app.seat().serial = serial;
                app.seat().button_time = time;
                let (x, y) = app.seat().position;
                let pressed = state == wl_pointer::ButtonState::Pressed;

                if pressed {
                    app.seat().press_serial = serial;
                }

                if let Some(key) = app.seat().pointer_focus {
                    app.pointer_event(
                        key,
                        PointerEvent::Button {
                            button,
                            pressed,
                            x,
                            y,
                        },
                    );
                }
            }
            wl_pointer::Event::Axis {
                axis: WEnum::Value(wl_pointer::Axis::VerticalScroll),
                value,
                ..
            } => {
                if let Some(key) = app.seat().pointer_focus {
                    app.pointer_event(key, PointerEvent::Scroll { vertical: value });
                }
            }
            _ => {}
        }
    }
}
