//! Input through the real device path: one keyboard, one absolute pointer and one
//! multi-touch screen registered like hardware, fed evdev records that the compositor's
//! own decoders turn into events (`State::device_records`, as KMS does for routed devices).

use super::Input;
use crate::State;
use crate::input_devices::Spec;
use crate::output::outputs::output_at;
use stilra_input::Raw;
use stilra_input::codes::ABS_MT_POSITION_X;
use stilra_input::codes::ABS_MT_POSITION_Y;
use stilra_input::codes::ABS_MT_SLOT;
use stilra_input::codes::ABS_MT_TRACKING_ID;
use stilra_input::codes::ABS_X;
use stilra_input::codes::ABS_Y;
use stilra_input::codes::EV_ABS;
use stilra_input::codes::EV_KEY;
use stilra_input::codes::EV_REL;
use stilra_input::codes::EV_SYN;
use stilra_input::codes::REL_WHEEL;
use stilra_input::codes::SYN_REPORT;
use stilra_input::touchscreen::Range;

pub(super) struct Devices {
    keyboard: usize,
    pointer: usize,
    touch: usize,
}

impl Devices {
    /// Registers the devices; axis ranges span the output so a raw value is a pixel.
    pub(super) fn add(state: &mut State, (width, height): (i32, i32)) -> Self {
        let x = Range {
            minimum: 0,
            maximum: width - 1,
        };

        let y = Range {
            minimum: 0,
            maximum: height - 1,
        };

        Self {
            keyboard: state.add_input_device("fixture keyboard", Spec::Keyboard),
            pointer: state.add_input_device("fixture pointer", Spec::AbsoluteMouse([x, y])),
            touch: state.add_input_device(
                "fixture touchscreen",
                Spec::Touchscreen {
                    x,
                    y,
                    single: false,
                },
            ),
        }
    }

    pub(super) fn deliver(&self, state: &mut State, input: Input) {
        // An absolute device belongs to one output, here the first. On the others the
        // pointer arrives as a mouse brings it: at a position in the canvas.
        if let Input::PointerTo { x, y } = input
            && output_at(state, (x, y)) != 0
        {
            let time = (stilra_sys::time::monotonic_ns() / 1_000_000) as u32;
            state.pointer.motion.note_client_event();
            state.motion(time, x, y);
            return;
        }

        let pixel = |value: f64| value.round() as i32;

        let (device, records): (usize, &[(u16, u16, i32)]) = match input {
            Input::Key { code, down } => (self.keyboard, &[(EV_KEY, key(code), i32::from(down))]),
            Input::Button { code, down } => (self.pointer, &[(EV_KEY, key(code), i32::from(down))]),
            Input::PointerTo { x, y } => (
                self.pointer,
                &[(EV_ABS, ABS_X, pixel(x)), (EV_ABS, ABS_Y, pixel(y))],
            ),
            Input::Wheel { notches } => (self.pointer, &[(EV_REL, REL_WHEEL, notches)]),
            Input::TouchDown { slot, x, y } => (
                self.touch,
                &[
                    (EV_ABS, ABS_MT_SLOT, slot as i32),
                    (EV_ABS, ABS_MT_TRACKING_ID, slot as i32),
                    (EV_ABS, ABS_MT_POSITION_X, pixel(x)),
                    (EV_ABS, ABS_MT_POSITION_Y, pixel(y)),
                ],
            ),
            Input::TouchMotion { slot, x, y } => (
                self.touch,
                &[
                    (EV_ABS, ABS_MT_SLOT, slot as i32),
                    (EV_ABS, ABS_MT_POSITION_X, pixel(x)),
                    (EV_ABS, ABS_MT_POSITION_Y, pixel(y)),
                ],
            ),
            Input::TouchUp { slot } => (
                self.touch,
                &[
                    (EV_ABS, ABS_MT_SLOT, slot as i32),
                    (EV_ABS, ABS_MT_TRACKING_ID, -1),
                ],
            ),
        };

        let time_us = stilra_sys::time::monotonic_ns() / 1_000;
        let raw = |&(kind, code, value): &(u16, u16, i32)| Raw {
            time_us,
            kind,
            code,
            value,
        };

        let frame: Vec<Raw> = records
            .iter()
            .chain([&(EV_SYN, SYN_REPORT, 0)])
            .map(raw)
            .collect();

        state.device_records(device, &frame);
    }
}

fn key(code: u32) -> u16 {
    u16::try_from(code).expect("evdev key code")
}
