//! `wl_pointer` events to [`PointerEvent`]s.

use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum,
    protocol::wl_pointer::{self, WlPointer},
};

use super::{PointerEvent, ScrollSource, Seat, SeatHandler};

impl<D> Dispatch<WlPointer, (), D> for Seat<D::Key>
where
    D: SeatHandler + Dispatch<WlPointer, ()>,
{
    fn event(
        app: &mut D,
        pointer: &WlPointer,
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
                app.seat().axis = AxisFrame::default();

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
            event => axis_event(app, pointer, event),
        }
    }
}

/// Collects `axis*` events into the seat's pending frame; `frame` delivers it.
fn axis_event<D: SeatHandler>(app: &mut D, pointer: &WlPointer, event: wl_pointer::Event) {
    use wl_pointer::Event;

    match event {
        Event::Axis {
            time,
            axis: WEnum::Value(axis),
            value,
        } => {
            let frame = &mut app.seat().axis;
            *frame.pixels(axis) += value;
            frame.touch(time);
            flush_unbatched(app, pointer);
        }
        Event::AxisSource {
            axis_source: WEnum::Value(source),
        } => app.seat().axis.source = scroll_source(source),
        Event::AxisStop {
            time,
            axis: WEnum::Value(axis),
        } => {
            let frame = &mut app.seat().axis;
            *frame.stopped(axis) = true;
            frame.touch(time);
            flush_unbatched(app, pointer);
        }
        Event::AxisDiscrete {
            axis: WEnum::Value(axis),
            discrete,
        } => {
            let frame = &mut app.seat().axis;

            if !frame.high_resolution {
                *frame.notches(axis) += f64::from(discrete);
            }
        }
        Event::AxisValue120 {
            axis: WEnum::Value(axis),
            value120,
        } => {
            let frame = &mut app.seat().axis;
            frame.high_resolution = true;
            *frame.notches(axis) += f64::from(value120) / 120.0;
            frame.pending = true;
        }
        Event::Frame => flush(app),
        _ => {}
    }
}

/// Axis events of one `wl_pointer.frame`.
#[derive(Default)]
pub(super) struct AxisFrame {
    pixels: (f64, f64),
    notches: (f64, f64),
    stop: (bool, bool),
    source: ScrollSource,
    time: u32,
    high_resolution: bool,
    pending: bool,
}

impl AxisFrame {
    fn pixels(&mut self, axis: wl_pointer::Axis) -> &mut f64 {
        match axis {
            wl_pointer::Axis::HorizontalScroll => &mut self.pixels.0,
            _ => &mut self.pixels.1,
        }
    }

    fn notches(&mut self, axis: wl_pointer::Axis) -> &mut f64 {
        match axis {
            wl_pointer::Axis::HorizontalScroll => &mut self.notches.0,
            _ => &mut self.notches.1,
        }
    }

    fn stopped(&mut self, axis: wl_pointer::Axis) -> &mut bool {
        match axis {
            wl_pointer::Axis::HorizontalScroll => &mut self.stop.0,
            _ => &mut self.stop.1,
        }
    }

    fn touch(&mut self, time: u32) {
        self.time = time;
        self.pending = true;
    }
}

fn scroll_source(source: wl_pointer::AxisSource) -> ScrollSource {
    match source {
        wl_pointer::AxisSource::Wheel => ScrollSource::Wheel,
        wl_pointer::AxisSource::WheelTilt => ScrollSource::WheelTilt,
        wl_pointer::AxisSource::Finger => ScrollSource::Finger,
        wl_pointer::AxisSource::Continuous => ScrollSource::Continuous,
        _ => ScrollSource::Unknown,
    }
}

/// Servers older than `wl_pointer` v5 send no `frame`: every axis event is its own frame.
fn flush_unbatched<D: SeatHandler>(app: &mut D, pointer: &WlPointer) {
    if pointer.version() < 5 {
        flush(app);
    }
}

fn flush<D: SeatHandler>(app: &mut D) {
    let frame = std::mem::take(&mut app.seat().axis);

    if !frame.pending {
        return;
    }

    if let Some(key) = app.seat().pointer_focus {
        let mods = app.seat().keys.mods();
        app.pointer_event(
            key,
            PointerEvent::Scroll {
                vertical: frame.pixels.1,
                horizontal: frame.pixels.0,
                source: frame.source,
                notches: (frame.notches.0, frame.notches.1),
                stop: frame.stop,
                time: frame.time,
                mods,
            },
        );
    }
}
