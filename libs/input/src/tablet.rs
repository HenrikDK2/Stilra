//! Basic evdev pen and pad decoding.

use crate::{Raw, codes::*, touchscreen::Range};

pub const BTN_TOOL_PEN: u16 = 0x140;
pub const BTN_TOUCH: u16 = 0x14a;
pub const PEN_BUTTONS: [u16; 3] = [0x14b, 0x14c, 0x149];
pub const PAD_BUTTON_FIRST: u16 = 0x100;
pub const PAD_BUTTON_COUNT: u16 = 10;
pub const ABS_PRESSURE: u16 = 0x18;
const SYN_DROPPED: u16 = 3;

/// Absolute axes reported by a pen device.
#[derive(Debug, Clone, Copy)]
pub struct TabletAxes {
    pub x: Range,
    pub y: Range,
    pub pressure: Option<Range>,
}

/// Pen state at an evdev report boundary.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TabletFrame {
    pub x: f64,
    pub y: f64,
    pub pressure: Option<u32>,
    pub near: bool,
    pub down: bool,
    pub buttons: u8,
}

#[derive(Default, PartialEq, Eq, Clone, Copy)]
struct Sample {
    x: i32,
    y: i32,
    pressure: i32,
    near: bool,
    down: bool,
    buttons: u8,
}

/// Decodes pen reports without allocating as the tool moves.
///
/// ```
/// use stilra_input::{tablet::{Tablet, TabletAxes}, touchscreen::Range};
/// let range = Range { minimum: 0, maximum: 1000 };
/// let mut pen = Tablet::new(TabletAxes { x: range, y: range, pressure: None });
/// assert!(pen.event(Default::default()).is_none());
/// ```
pub struct Tablet {
    axes: TabletAxes,
    sample: Sample,
    last: Sample,
    dropped: bool,
}

impl Tablet {
    pub fn new(axes: TabletAxes) -> Self {
        Self {
            axes,
            sample: Sample::default(),
            last: Sample::default(),
            dropped: false,
        }
    }

    pub fn event(&mut self, raw: Raw) -> Option<TabletFrame> {
        match (raw.kind, raw.code) {
            (EV_SYN, SYN_DROPPED) => {
                self.dropped = true;
                self.sample = Sample::default();
                return self.frame();
            }
            (EV_SYN, SYN_REPORT) if self.dropped => self.dropped = false,
            _ if self.dropped => {}
            (EV_SYN, SYN_REPORT) => return self.frame(),
            (EV_ABS, ABS_X) => self.sample.x = raw.value,
            (EV_ABS, ABS_Y) => self.sample.y = raw.value,
            (EV_ABS, ABS_PRESSURE) => self.sample.pressure = raw.value,
            (EV_KEY, BTN_TOOL_PEN) => {
                self.sample.near = raw.value != 0;

                if !self.sample.near {
                    self.sample.down = false;
                    self.sample.buttons = 0;
                }
            }
            (EV_KEY, BTN_TOUCH) => self.sample.down = raw.value != 0,
            (EV_KEY, code) => {
                if let Some(index) = PEN_BUTTONS.iter().position(|&button| button == code) {
                    let mask = 1 << index;
                    self.sample.buttons =
                        (self.sample.buttons & !mask) | if raw.value == 0 { 0 } else { mask };
                }
            }
            _ => {}
        }

        None
    }

    fn frame(&mut self) -> Option<TabletFrame> {
        if self.sample == self.last {
            return None;
        }

        self.last = self.sample;
        let sample = self.sample;

        Some(TabletFrame {
            x: self.axes.x.normalize(sample.x),
            y: self.axes.y.normalize(sample.y),
            pressure: self
                .axes
                .pressure
                .map(|axis| (axis.normalize(sample.pressure) * 65535.0).round() as u32),
            near: sample.near,
            down: sample.down,
            buttons: sample.buttons,
        })
    }
}
