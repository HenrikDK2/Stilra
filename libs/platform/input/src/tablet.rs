//! Basic evdev pen and pad decoding.

use crate::{Raw, codes::*, touchscreen::Range};

pub const BTN_TOOL_PEN: u16 = 0x140;
pub const BTN_TOUCH: u16 = 0x14a;
pub const PEN_BUTTONS: [u16; 8] = [0x14b, 0x14c, 0x149, 0x110, 0x111, 0x112, 0x113, 0x114];
pub const PAD_BUTTON_FIRST: u16 = 0x100;
pub const PAD_BUTTON_COUNT: u16 = 10;
pub const ABS_PRESSURE: u16 = 0x18;
pub const PAD_AXES: [u16; 4] = [0x08, 0x06, 0x03, 0x04];
const ABS_MISC: u16 = 0x28;
const SYN_DROPPED: u16 = 3;

/// One pad ring (degrees) or strip (0–65535). None ends the contact.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PadMotion {
    Ring(usize, Option<f64>),
    Strip(usize, Option<u32>),
}

/// A pad's buttons and axis ranges, with the two ring slots followed by the two strip slots.
#[derive(Debug, Clone, Copy)]
pub struct PadAxes {
    pub buttons: u16,
    pub axes: [Option<Range>; 4],
}

pub struct Pad {
    pub axes: PadAxes,
    pending: [Option<i32>; 4],
    held: u16,
    active: [bool; 4],
    left: bool,
    dropped: bool,
}

impl Pad {
    pub fn new(axes: PadAxes) -> Self {
        Self {
            axes,
            pending: [None; 4],
            held: 0,
            active: [false; 4],
            left: false,
            dropped: false,
        }
    }

    pub fn event(&mut self, raw: Raw, out: &mut impl FnMut(crate::Event)) {
        match (raw.kind, raw.code) {
            (EV_SYN, SYN_DROPPED) => {
                self.dropped = true;
                for button in 0..self.axes.buttons.count_ones() {
                    if self.held & (1 << button) != 0 {
                        out(crate::Event::TabletPadButton {
                            button,
                            down: false,
                        });
                    }
                }
                self.held = 0;
                self.pending = self.active.map(|active| active.then_some(-1));
                self.frame(out);
            }
            (EV_SYN, SYN_REPORT) if self.dropped => self.dropped = false,
            _ if self.dropped => {}
            (EV_SYN, SYN_REPORT) => self.frame(out),
            (EV_ABS, ABS_MISC) => self.left = raw.value == 0,
            (EV_ABS, code) => {
                if let Some(index) = PAD_AXES.iter().position(|axis| *axis == code) {
                    self.pending[index] = Some(raw.value);
                }
            }
            (EV_KEY, code) if (0..=1).contains(&raw.value) => {
                let index = code.wrapping_sub(PAD_BUTTON_FIRST);

                if index < PAD_BUTTON_COUNT && self.axes.buttons & (1 << index) != 0 {
                    let button = (self.axes.buttons & ((1 << index) - 1)).count_ones();
                    let mask = 1 << button;
                    let down = raw.value == 1;
                    if (self.held & mask != 0) != down {
                        self.held ^= mask;
                        out(crate::Event::TabletPadButton { button, down });
                    }
                }
            }
            _ => {}
        }
    }

    fn frame(&mut self, out: &mut impl FnMut(crate::Event)) {
        // Legacy Wacom pads also report angle zero on lift. Pad proximity
        // distinguishes that report from motion to zero degrees.
        if std::mem::take(&mut self.left) {
            self.pending = [Some(-1); 4];
        }

        for (index, value) in self.pending.iter_mut().enumerate() {
            let (Some(raw), Some(range)) = (value.take(), self.axes.axes[index]) else {
                continue;
            };

            let ring = index < 2;

            let position = if ring {
                (range.maximum >= range.minimum && raw >= range.minimum.max(0)).then(|| {
                    // The last count is one tick short of a full revolution.
                    let counts = f64::from(range.maximum) - f64::from(range.minimum) + 1.0;
                    ((f64::from(raw) - f64::from(range.minimum)) / counts).rem_euclid(1.0)
                })
            } else {
                (raw > 0).then(|| {
                    // Wacom strips expose one bit per segment, low to high.
                    if range.minimum == 0
                        && range.maximum > 1
                        && (range.maximum as u32 + 1).is_power_of_two()
                    {
                        (f64::from(raw.ilog2()) / f64::from(range.maximum.ilog2())).clamp(0.0, 1.0)
                    } else {
                        range.normalize(raw)
                    }
                })
            };
            let was_active = std::mem::replace(&mut self.active[index], position.is_some());

            if position.is_none() && !was_active {
                continue;
            }

            let motion = if ring {
                PadMotion::Ring(index, position.map(|p| p * 360.0))
            } else {
                PadMotion::Strip(index - 2, position.map(|p| (p * 65535.0).round() as u32))
            };
            out(crate::Event::TabletPadMotion(motion));
        }
    }
}

/// Tool identity signalled by the kernel on proximity changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolKind {
    Pen,
    Eraser,
    Airbrush,
    Mouse,
    Lens,
}

impl ToolKind {
    pub const CODES: [(u16, Self); 5] = [
        (BTN_TOOL_PEN, Self::Pen),
        (0x141, Self::Eraser),
        (0x144, Self::Airbrush),
        (0x146, Self::Mouse),
        (0x147, Self::Lens),
    ];
}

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
    pub tool: Option<ToolKind>,
    pub down: bool,
    pub buttons: u8,
}

#[derive(Default, PartialEq, Eq, Clone, Copy)]
struct Sample {
    x: i32,
    y: i32,
    pressure: i32,
    tool: Option<ToolKind>,
    down: bool,
    buttons: u8,
}

/// Decodes pen reports without allocating as the tool moves.
///
/// ```text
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
            (EV_KEY, BTN_TOUCH) => self.sample.down = raw.value != 0,
            (EV_KEY, code) => {
                if let Some((_, kind)) = ToolKind::CODES.iter().find(|(key, _)| *key == code) {
                    if raw.value != 0 {
                        self.sample.tool = Some(*kind);
                    } else if self.sample.tool == Some(*kind) {
                        self.sample.tool = None;
                        self.sample.down = false;
                        self.sample.buttons = 0;
                    }
                } else if let Some(index) = PEN_BUTTONS.iter().position(|&button| button == code) {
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
            tool: sample.tool,
            down: sample.down,
            buttons: sample.buttons,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pad_ring_rejects_inverted_range_and_strip_clamps_to_max() {
        let mut pad = Pad::new(PadAxes {
            buttons: 0,
            axes: [
                Some(Range {
                    minimum: 10,
                    maximum: 9,
                }),
                None,
                Some(Range {
                    minimum: 0,
                    maximum: 15,
                }),
                None,
            ],
        });
        let mut events = Vec::new();
        let mut send = |kind, code, value| {
            pad.event(
                Raw {
                    time_us: 0,
                    kind,
                    code,
                    value,
                },
                &mut |event| events.push(event),
            );
        };

        send(EV_ABS, PAD_AXES[0], 10);
        send(EV_ABS, PAD_AXES[2], 1 << 20);
        send(EV_SYN, SYN_REPORT, 0);

        assert_eq!(
            events,
            vec![crate::Event::TabletPadMotion(PadMotion::Strip(
                0,
                Some(65535)
            ))]
        );
    }
}
