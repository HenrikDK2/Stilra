//! Device events delivered to clients and the compositor.

use super::{Devices, Spec};
use crate::input_devices::DeviceApplyStateParent;
use crate::input_devices::touch::TouchState as _;
use crate::input_devices::touch::TouchStateParent as _;
use crate::ownership::OwnershipState as _;
use crate::ownership::Source;
use crate::pointer::PointerEventState as _;
use crate::pointer::PointerEventStateApi as _;
use crate::pointer::motion::PointerMotionState as _;
use crate::pointer_gestures::GestureDeliveryState as _;
use stilra_input::{Event, Raw};
use wayland_server::{
    Resource,
    protocol::wl_pointer::{Axis, AxisSource, ButtonState, WlPointer},
};
use wm_compose::pointer_follow::PointerFollowState as _;
use wm_idle::evaluate::IdleEvaluateState as _;
use wm_input_base::input::pointer::coalesce::CoalesceState as _;
use wm_input_base::input::pointer::space::PointerSpaceState as _;
use wm_links::contracts::SeatPointerGesturesState as _;
use wm_output::outputs;
use wm_proto_base::handlers::seat::tablet::SeatTabletState as _;
use wm_proto_base::handlers::seat::{input_method::ImeGrab as _, tablet::Hardware};
use wm_state::State;
use wm_window::outputs::output_at;

pub trait DeviceApplyState {
    fn add_input_device(&mut self, name: &str, spec: Spec) -> usize;

    /// Decodes `records` of device `id` and delivers the events they produce.
    fn device_records(&mut self, id: usize, records: &[Raw]);

    fn device_records_from(&mut self, id: usize, records: &[Raw], monotonic: bool);

    /// Applies `input` blocks at startup and on reload, including key repeat.
    fn configure_input(
        &mut self,
        rules: Vec<wm_settings::config::InputRule>,
        swipe: bool,
        actions: [[Option<wm_settings::config::SwipeAction>; 2]; 2],
    );

    /// Maps motion measured along the native output axes.
    fn native_pointer_relative(
        &mut self,
        time: u32,
        delta: (f64, f64),
        unaccelerated: (f64, f64),
        source: Option<u64>,
    );

    /// Moves the pointer by a logical delta, kept within the output layout.
    fn pointer_relative(
        &mut self,
        time: u32,
        delta: (f64, f64),
        unaccelerated: (f64, f64),
        source: Option<u64>,
    );
}

impl DeviceApplyState for State {
    fn add_input_device(&mut self, name: &str, spec: Spec) -> usize {
        let id = self.seat.devices.add(name, spec);
        let wheels = &mut self.seat.handlers.wheel_remainders;

        if id == wheels.len() {
            wheels.push([0; 2]);
        } else {
            // Hotplug can reuse a previous device slot.
            wheels[id] = [0; 2];
        }

        let hardware = match spec {
            Spec::Tablet(axes) => Some(Hardware::Pen {
                pressure: axes.pressure.is_some(),
            }),
            Spec::TabletPad(axes) => Some(Hardware::Pad(axes)),
            _ => None,
        };

        if let Some(hardware) = hardware {
            wm_proto_base::handlers::seat::tablet::add(
                &mut self.seat.handlers.tablets,
                id,
                name,
                hardware,
            );
        }

        id
    }

    fn device_records(&mut self, id: usize, records: &[Raw]) {
        self.device_records_from(id, records, false);
    }

    fn device_records_from(&mut self, id: usize, records: &[Raw], monotonic: bool) {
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
                    self.pointer.motion.note_client_event();
                    self.note_input();
                    let index = *output_index
                        .get_or_insert_with(|| outputs::touched(&self.outputs, devices_output));

                    if let Event::Tablet(frame) = event {
                        self.tablet_frame(id, time, index, frame);
                    } else if let Some((x, y)) = self.touch_event(id, time, index, event) {
                        self.motion(time, x, y);
                    }
                }
                Event::TouchUp { .. } | Event::TouchFrame | Event::TouchCancel => {
                    self.pointer.motion.note_client_event();
                    self.touch_event(id, time, 0, event);
                }
                Event::TabletPadMotion(motion) => {
                    self.pointer.motion.note_client_event();
                    self.note_input();
                    self.seat.handlers.tablets.pad_motion(id, time, motion);
                }
                Event::TabletPadButton { button, down } => {
                    self.pointer.motion.note_client_event();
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

    fn configure_input(
        &mut self,
        rules: Vec<wm_settings::config::InputRule>,
        swipe: bool,
        actions: [[Option<wm_settings::config::SwipeAction>; 2]; 2],
    ) {
        self.cancel_touches();
        self.cancel_workspace_swipe();
        self.seat.handlers.gestures.configure(swipe, actions);
        self.seat.devices.configure(rules);
        self.seat.handlers.wheel_remainders.fill([0; 2]);

        let (rate, delay) = self.seat.devices.repeat();

        for keyboard in self
            .seat
            .keyboards
            .iter()
            .filter(|k| k.object.version() >= 4)
        {
            keyboard.object.repeat_info(rate as i32, delay as i32);
        }

        self.ime_grab_repeat();
    }

    fn native_pointer_relative(
        &mut self,
        time: u32,
        delta: (f64, f64),
        unaccelerated: (f64, f64),
        source: Option<u64>,
    ) {
        let output = output_at(self, self.pointer.hover.position);
        let transform = self.outputs[output].transform;
        self.pointer_relative(
            time,
            transform.point(delta, (0.0, 0.0)),
            transform.point(unaccelerated, (0.0, 0.0)),
            source,
        );
    }

    fn pointer_relative(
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
}

impl DeviceApplyStateParent for State {
    #[inline]
    fn apply_input(&mut self, id: usize, time: u32, raw_time: u64, event: Event, monotonic: bool) {
        // Routed motion can be batched. Timestamp the triggering record.
        let source = monotonic.then(|| raw_time.saturating_mul(1000));
        match event {
            Event::Key { code, down } => {
                self.pointer.motion.note_client_event();
                let input = self.trace.next_input_id();
                self.source_key(
                    (time, u32::from(code), down),
                    Source::Routed(id),
                    (input, source),
                    None,
                );
            }
            Event::Motion {
                dx,
                dy,
                unaccelerated,
            } => {
                self.native_pointer_relative(time, (dx, dy), unaccelerated, source);
            }
            Event::Button { code, down } => {
                self.pointer.motion.note_client_event();
                let state = if down {
                    ButtonState::Pressed
                } else {
                    ButtonState::Released
                };

                self.source_button((time, u32::from(code), state), Source::Routed(id), source);
            }
            Event::Scroll { dx, dy } => self.pointer_scroll(id, time, dx, dy, AxisSource::Finger),
            Event::Wheel { dx, dy } => self.pointer_scroll(id, time, dx, dy, AxisSource::Wheel),
            Event::ScrollEnd => {
                self.pointer.motion.note_client_event();
                self.pointer_scroll_end(time);
            }
            gesture => {
                self.pointer.motion.note_client_event();
                self.note_input();
                self.gesture_event(id, time, raw_time, gesture);
            }
        }
    }
}

trait DeviceApplyStateLocal {
    fn pointer_scroll(&mut self, id: usize, time: u32, dx: f64, dy: f64, source: AxisSource);

    /// Tells clients that finger scrolling stopped, so they can start kinetic scrolling.
    fn pointer_scroll_end(&mut self, time: u32);
}

impl DeviceApplyStateLocal for State {
    fn pointer_scroll(&mut self, id: usize, time: u32, dx: f64, dy: f64, source: AxisSource) {
        self.pointer.motion.note_client_event();
        self.flush_hover_focus();
        self.flush_motion();
        self.note_input();

        let wheel = matches!(source, AxisSource::Wheel);
        let legacy = if wheel
            && self
                .pointer_targets()
                .any(|p| (5..8).contains(&p.version()))
        {
            legacy_wheel(&mut self.seat.handlers.wheel_remainders[id], [dx, dy])
        } else {
            [0.; 2]
        };

        for pointer in self.pointer_targets() {
            let [dx, dy] = if wheel && (5..8).contains(&pointer.version()) {
                legacy
            } else {
                [dx, dy]
            };

            if dx == 0. && dy == 0. {
                continue;
            }

            if pointer.version() >= 5 {
                pointer.axis_source(source);
            }

            for (axis, delta) in [(Axis::HorizontalScroll, dx), (Axis::VerticalScroll, dy)] {
                if delta == 0.0 {
                    continue;
                }

                if wheel {
                    wheel_detents(pointer, axis, delta);
                }

                pointer.axis(time, axis, delta);
            }

            self.finish_pointer_frame(pointer);
        }
    }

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

/// Keep each discrete event paired with its full axis distance. Sending partial
/// pixels separately would count them twice in clients that fall back to pixels.
fn legacy_wheel(remainder: &mut [i32; 2], pixels: [f64; 2]) -> [f64; 2] {
    use stilra_input::WHEEL_PX_PER_DETENT;

    std::array::from_fn(|axis| {
        let units = (pixels[axis] / WHEEL_PX_PER_DETENT * 120.).round() as i64;
        let total = i64::from(remainder[axis]) + units;
        remainder[axis] = (total % 120) as i32;
        (total / 120) as f64 * WHEEL_PX_PER_DETENT
    })
}
