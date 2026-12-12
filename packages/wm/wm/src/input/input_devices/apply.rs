//! Device events delivered to clients and the compositor.

use super::{Devices, Spec};
use crate::handlers::tablet::Hardware;
use crate::state::State;
use stilra_input::{Event, Raw};
use wayland_server::{
    Resource,
    protocol::wl_pointer::{Axis, AxisSource, ButtonState, WlPointer},
};

impl State {
    pub(crate) fn add_input_device(&mut self, name: &str, spec: Spec) -> usize {
        let id = self.seat.devices.add(name, spec);

        let hardware = match spec {
            Spec::Tablet(axes) => Some(Hardware::Pen {
                pressure: axes.pressure.is_some(),
            }),
            Spec::TabletPad(axes) => Some(Hardware::Pad(axes)),
            _ => None,
        };

        if let Some(hardware) = hardware {
            self.seat.handlers.tablets.add(id, name, hardware);
        }

        id
    }

    /// Decodes `records` of device `id` and delivers the events they produce.
    pub(crate) fn device_records(&mut self, id: usize, records: &[Raw]) {
        self.device_records_from(id, records, false);
    }

    pub(crate) fn device_records_from(&mut self, id: usize, records: &[Raw], monotonic: bool) {
        let time = (stilra_sys::time::monotonic_ns() / 1_000_000) as u32;
        // The registry leaves the state while events apply, so applying cannot reach it.
        let mut devices: Devices = std::mem::take(&mut self.seat.devices);

        let mut output_index = None;

        for &raw in records {
            devices.feed(id, raw, &mut |event, devices_output| match event {
                Event::AbsoluteMotion { .. }
                | Event::TouchDown { .. }
                | Event::TouchMotion { .. }
                | Event::Tablet(_) => {
                    self.note_input();
                    let index = *output_index.get_or_insert_with(|| {
                        self.outputs
                            .iter()
                            .position(|output| Some(output.name.as_str()) == devices_output)
                            .unwrap_or(0)
                    });

                    if let Event::Tablet(frame) = event {
                        self.tablet_frame(id, time, index, frame);
                    } else {
                        self.touch_event(id, time, index, event);
                    }
                }
                Event::TouchUp { .. } | Event::TouchFrame | Event::TouchCancel => {
                    self.touch_event(id, time, 0, event);
                }
                Event::TabletPadMotion(motion) => {
                    self.note_input();
                    self.seat.handlers.tablets.pad_motion(id, time, motion);
                }
                Event::TabletPadButton { button, down } => {
                    self.note_input();
                    self.seat
                        .handlers
                        .tablets
                        .pad_button(id, time, button, down)
                }
                _ => self.apply_input(id, time, raw.time_us, event, monotonic),
            });
        }

        self.seat.devices = devices;
    }

    /// Applies `input` blocks at startup and on reload, including key repeat.
    pub(crate) fn configure_input(
        &mut self,
        rules: Vec<wm_core::config::InputRule>,
        swipe: bool,
        actions: [[Option<wm_core::config::SwipeAction>; 2]; 2],
    ) {
        self.cancel_touches();
        self.cancel_workspace_swipe();
        self.seat.handlers.gestures.configure(swipe, actions);
        self.seat.devices.configure(rules);

        let (rate, delay) = self.seat.devices.repeat();

        for keyboard in self
            .seat
            .keyboards
            .iter()
            .filter(|k| k.object.version() >= 4)
        {
            keyboard.object.repeat_info(rate as i32, delay as i32);
        }
    }

    fn apply_input(&mut self, id: usize, time: u32, raw_time: u64, event: Event, monotonic: bool) {
        // Routed motion can be batched. Timestamp the triggering record.
        let source = monotonic.then(|| raw_time.saturating_mul(1000));
        match event {
            Event::Key { code, down } => self.key(time, u32::from(code), down),
            Event::Motion {
                dx,
                dy,
                unaccelerated,
            } => {
                self.native_pointer_relative(time, (dx, dy), unaccelerated, source);
            }
            Event::Button { code, down } => {
                let state = if down {
                    ButtonState::Pressed
                } else {
                    ButtonState::Released
                };

                self.pointer_button_from_device(time, u32::from(code), state, source);
            }
            Event::Scroll { dx, dy } => self.pointer_scroll(time, dx, dy, AxisSource::Finger),
            Event::Wheel { dx, dy } => self.pointer_scroll(time, dx, dy, AxisSource::Wheel),
            Event::ScrollEnd => self.pointer_scroll_end(time),
            gesture => {
                self.note_input();
                self.gesture_event(id, time, raw_time, gesture);
            }
        }
    }

    /// Maps motion measured along the native output axes.
    pub(crate) fn native_pointer_relative(
        &mut self,
        time: u32,
        delta: (f64, f64),
        unaccelerated: (f64, f64),
        source: Option<u64>,
    ) {
        let output = self.output_at(self.hover.position);
        let transform = self.outputs[output].transform;
        self.pointer_relative(
            time,
            transform.point(delta, (0.0, 0.0)),
            transform.point(unaccelerated, (0.0, 0.0)),
            source,
        );
    }

    /// Moves the pointer by a logical delta, kept within the output layout.
    pub(crate) fn pointer_relative(
        &mut self,
        time: u32,
        delta: (f64, f64),
        unaccelerated: (f64, f64),
        source: Option<u64>,
    ) {
        self.motion_with_delta(
            time,
            self.pointer_moved_by(delta),
            delta,
            unaccelerated,
            source,
        );
    }

    fn pointer_scroll(&mut self, time: u32, dx: f64, dy: f64, source: AxisSource) {
        self.flush_motion();
        self.note_input();

        for pointer in self.pointer_targets() {
            if pointer.version() >= 5 {
                pointer.axis_source(source);
            }

            for (axis, delta) in [(Axis::HorizontalScroll, dx), (Axis::VerticalScroll, dy)] {
                if delta == 0.0 {
                    continue;
                }

                if matches!(source, AxisSource::Wheel) {
                    wheel_detents(pointer, axis, delta);
                }

                pointer.axis(time, axis, delta);
            }

            self.finish_pointer_frame(pointer);
        }
    }

    /// Tells clients that finger scrolling stopped, so they can start kinetic scrolling.
    fn pointer_scroll_end(&mut self, time: u32) {
        self.flush_motion();

        for pointer in self.pointer_targets().filter(|p| p.version() >= 5) {
            pointer.axis_source(AxisSource::Finger);
            pointer.axis_stop(time, Axis::HorizontalScroll);
            pointer.axis_stop(time, Axis::VerticalScroll);
            self.finish_pointer_frame(pointer);
        }
    }
}

/// Reports wheel travel as detents: `axis_value120` from version 8, `axis_discrete` from 5 to 7.
fn wheel_detents(pointer: &WlPointer, axis: Axis, delta: f64) {
    let detents = delta / stilra_input::WHEEL_PX_PER_DETENT;

    if pointer.version() >= 8 {
        pointer.axis_value120(axis, (detents * 120.0).round() as i32);
    } else if pointer.version() >= 5 {
        pointer.axis_discrete(axis, detents.round() as i32);
    }
}
