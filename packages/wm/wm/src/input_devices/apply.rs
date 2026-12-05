//! Device events delivered to clients and the compositor.

use super::{Devices, Spec};
use crate::handlers::tablet::Hardware;
use crate::state::State;
use stilra_input::{Event, Raw};
use wayland_server::{
    Resource,
    protocol::wl_pointer::{Axis, AxisSource, ButtonState},
};

impl State {
    pub(crate) fn add_input_device(&mut self, name: &str, spec: Spec) -> usize {
        let id = self.devices.add(name, spec);

        let hardware = match spec {
            Spec::Tablet(axes) => Some(Hardware::Pen {
                pressure: axes.pressure.is_some(),
            }),
            Spec::TabletPad(mask) => Some(Hardware::Pad {
                buttons: mask.count_ones(),
            }),
            _ => None,
        };

        if let Some(hardware) = hardware {
            self.tablets.add(id, name, hardware);
        }

        id
    }

    /// Decodes `records` of device `id` and delivers the events they produce.
    pub(crate) fn device_records(&mut self, id: usize, records: &[Raw]) {
        let time = (stilra_sys::time::monotonic_ns() / 1_000_000) as u32;
        // The registry leaves the state while events apply, so applying cannot reach it.
        let mut devices: Devices = std::mem::take(&mut self.devices);

        let mut output_index = None;

        for &raw in records {
            devices.feed(id, raw, &mut |event, devices_output| match event {
                Event::TouchDown { .. } | Event::TouchMotion { .. } | Event::Tablet(_) => {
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
                Event::TabletPadButton { button, down } => {
                    self.note_input();
                    self.tablets.pad_button(id, time, button, down)
                }
                _ => self.apply_input(time, event),
            });
        }

        self.devices = devices;
    }

    /// Applies `input` blocks at startup and on reload, including key repeat.
    pub(crate) fn configure_input(&mut self, rules: Vec<wm_core::config::InputRule>, swipe: bool) {
        self.cancel_touches();
        self.gestures.workspace_swipe = swipe;
        self.devices.configure(rules);

        let (rate, delay) = self.devices.repeat();

        for keyboard in self.keyboards.iter().filter(|k| k.object.version() >= 4) {
            keyboard.object.repeat_info(rate as i32, delay as i32);
        }
    }

    pub(crate) fn apply_input(&mut self, time: u32, event: Event) {
        match event {
            Event::Key { code, down } => self.key(time, u32::from(code), down),
            Event::Motion { dx, dy } => self.pointer_relative(time, dx, dy),
            Event::Button { code, down } => {
                let state = if down {
                    ButtonState::Pressed
                } else {
                    ButtonState::Released
                };

                self.pointer_button(time, u32::from(code), state);
            }
            Event::Scroll { dx, dy } => self.pointer_scroll(time, dx, dy, AxisSource::Finger),
            Event::Wheel { dx, dy } => self.pointer_scroll(time, dx, dy, AxisSource::Wheel),
            Event::ScrollEnd => self.pointer_scroll_end(time),
            gesture => {
                self.note_input();
                self.gesture_event(time, gesture);
            }
        }
    }

    /// Moves the pointer by `dx`, `dy` pixels, kept on the output.
    pub(crate) fn pointer_relative(&mut self, time: u32, dx: f64, dy: f64) {
        let (x, y) = self.host.position;
        let x = (x + dx).clamp(0.0, f64::from(self.w - 1));
        let y = (y + dy).clamp(0.0, f64::from(self.h - 1));

        self.motion(time, x, y);
    }

    fn pointer_scroll(&mut self, time: u32, dx: f64, dy: f64, source: AxisSource) {
        self.note_input();

        for pointer in self.pointer_targets() {
            if pointer.version() >= 5 {
                pointer.axis_source(source);
            }

            if dx != 0.0 {
                pointer.axis(time, Axis::HorizontalScroll, dx);
            }

            if dy != 0.0 {
                pointer.axis(time, Axis::VerticalScroll, dy);
            }

            if pointer.version() >= 5 {
                pointer.frame();
            }
        }
    }

    /// Tells clients that finger scrolling stopped, so they can start kinetic scrolling.
    fn pointer_scroll_end(&mut self, time: u32) {
        for pointer in self.pointer_targets().filter(|p| p.version() >= 5) {
            pointer.axis_source(AxisSource::Finger);
            pointer.axis_stop(time, Axis::HorizontalScroll);
            pointer.axis_stop(time, Axis::VerticalScroll);
            pointer.frame();
        }
    }
}
