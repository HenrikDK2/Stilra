//! Touchpad: multitouch frames to motion, taps, clicks, scrolling and gestures.

mod modes;
mod slots;
mod tap;
#[cfg(test)]
mod tests;

use crate::{Accel, Event, Raw, Settings, codes::*};
use modes::Mode;
use slots::{Contact, Slots};
use tap::Tap;

/// Pointer pixels for one millimetre of finger travel at unit gain.
const POINTER_PX_PER_MM: f64 = 15.0;
/// Contacts this close to the left or right border are palms.
const PALM_EDGE: f64 = 0.04;
/// How long a key press blocks new touches.
const TYPING_US: u64 = 500_000;
/// Longest frame gap that counts for speed; longer pauses count as this.
const LONGEST_FRAME_US: u64 = 100_000;

/// Pad size and resolution, in device units.
#[derive(Debug, Clone, Copy)]
struct Geometry {
    width: f64,
    units_per_mm_x: f64,
    units_per_mm_y: f64,
}

impl Geometry {
    fn millimetres(&self, dx: f64, dy: f64) -> (f64, f64) {
        (dx / self.units_per_mm_x, dy / self.units_per_mm_y)
    }
}

/// Decodes one touchpad.
///
/// Feed every record through [`Touchpad::event`]; events come out of the
/// callback at frame ends (`SYN_REPORT`) and clicks. No allocation per record.
pub struct Touchpad {
    settings: Settings,
    accel: Accel,
    geometry: Geometry,
    slots: Slots,
    tap: Tap,
    drag: tap::Drag,
    minimum_x: i32,
    vertical: Option<crate::touchscreen::Range>,
    dropped: bool,
    mode: Mode,
    /// Live fingers at the last frame.
    fingers: usize,
    last_frame_us: u64,
    typing_until_us: u64,
    /// Button a physical click pressed, to release the same one.
    clicks: [Option<u16>; 3],
    clicked_this_frame: bool,
}

impl Touchpad {
    /// `width` is the X axis span; resolutions are units per millimetre.
    pub fn new(settings: Settings, width: i32, units_per_mm_x: i32, units_per_mm_y: i32) -> Self {
        Self {
            settings,
            accel: Accel::new(settings.profile, settings.speed),
            geometry: Geometry {
                width: f64::from(width.max(1)),
                units_per_mm_x: f64::from(units_per_mm_x.max(1)),
                units_per_mm_y: f64::from(units_per_mm_y.max(1)),
            },
            slots: Slots::default(),
            tap: Tap::default(),
            drag: tap::Drag::default(),
            minimum_x: 0,
            vertical: None,
            dropped: false,
            mode: Mode::Idle,
            fingers: 0,
            last_frame_us: 0,
            typing_until_us: 0,
            clicks: [None; 3],
            clicked_this_frame: false,
        }
    }

    /// Set the raw X origin before palm, edge and button-area classification.
    pub fn with_horizontal_minimum(mut self, minimum: i32) -> Self {
        self.minimum_x = minimum;
        self
    }

    /// Adds the measured vertical range for bottom-edge detection.
    pub fn with_vertical_range(mut self, range: Option<crate::touchscreen::Range>) -> Self {
        self.vertical = range;
        self
    }

    /// Applies new settings at once; fingers on the pad keep their gesture.
    pub fn configure(&mut self, settings: Settings) {
        self.settings = settings;
        self.accel = Accel::new(settings.profile, settings.speed);
    }

    /// A key was pressed at `time_us`: new touches are ignored for a moment.
    pub fn typing(&mut self, time_us: u64) {
        if self.settings.disable_while_typing {
            self.typing_until_us = time_us + TYPING_US;
        }
    }

    pub fn event(&mut self, raw: Raw, out: &mut impl FnMut(Event)) {
        match (raw.kind, raw.code) {
            (EV_SYN, SYN_DROPPED) => {
                self.end_mode(true, out);
                self.drag.release(out);
                for button in BTN_LEFT..=BTN_MIDDLE {
                    self.click(button, 0, out);
                }
                self.clicked_this_frame = false;
                self.slots = Slots::default();
                self.fingers = 0;
                self.mode = Mode::Idle;
                self.dropped = true;
            }
            (EV_SYN, SYN_REPORT) if self.dropped => self.dropped = false,
            _ if self.dropped => {}
            (EV_ABS, ABS_MT_POSITION_X) => self
                .slots
                .absolute(raw.code, raw.value.saturating_sub(self.minimum_x)),
            (EV_ABS, code) => self.slots.absolute(code, raw.value),
            (EV_KEY, button @ BTN_LEFT..=BTN_MIDDLE) => self.click(button, raw.value, out),
            (EV_SYN, SYN_REPORT) => self.frame(raw.time_us, out),
            _ => {}
        }
    }

    /// A physical press picks the button by finger count; release undoes it.
    fn click(&mut self, button: u16, value: i32, out: &mut impl FnMut(Event)) {
        let index = usize::from(button - BTN_LEFT);
        match (value, self.clicks[index]) {
            (1, None) => {
                self.drag.release(out);

                let code = if button != BTN_LEFT {
                    button
                } else if self.settings.button_areas {
                    self.area_button()
                } else {
                    match self.slots.live().count() {
                        2 => BTN_RIGHT,
                        3 => BTN_MIDDLE,
                        _ => BTN_LEFT,
                    }
                };

                self.clicks[index] = Some(code);
                self.clicked_this_frame = true;
                self.tap.spend();
                out(Event::Button { code, down: true });
            }
            (0, Some(code)) => {
                self.clicks[index] = None;
                out(Event::Button { code, down: false });
            }
            _ => {}
        }
    }

    fn frame(&mut self, time_us: u64, out: &mut impl FnMut(Event)) {
        let elapsed = time_us.saturating_sub(self.last_frame_us);
        self.last_frame_us = time_us;
        self.reject_palms(time_us);

        if !self.settings.tap || !self.settings.tap_drag {
            self.drag.release(out);
        }

        let count = self.slots.live().count();

        if count != self.fingers {
            self.change_fingers(count, time_us, out);
        }

        self.clicked_this_frame = false;
        self.update(elapsed.min(LONGEST_FRAME_US), out);
        self.slots.reset_reference();

        for slot in &mut self.slots.items {
            slot.fresh = false;
        }
    }

    fn area_button(&self) -> u16 {
        let contact = self
            .slots
            .items
            .iter()
            .filter(|slot| slot.active && slot.contact != Contact::Rejected)
            .max_by_key(|slot| slot.y);

        if let Some(slot) = contact
            && self
                .vertical
                .is_some_and(|range| range.normalize(slot.y) >= 0.88)
            && f64::from(slot.x) >= self.geometry.width * 0.5
        {
            BTN_RIGHT
        } else {
            BTN_LEFT
        }
    }

    /// Marks new contacts at the borders or during typing as palms.
    fn reject_palms(&mut self, time_us: u64) {
        let typing = time_us < self.typing_until_us;
        let (low, high) = (
            self.geometry.width * PALM_EDGE,
            self.geometry.width * (1.0 - PALM_EDGE),
        );

        for slot in self.slots.items.iter_mut().filter(|slot| slot.fresh) {
            let edge = f64::from(slot.x) < low || f64::from(slot.x) > high;

            let thumb = self.settings.thumb_detection
                && self
                    .vertical
                    .is_some_and(|range| range.normalize(slot.y) >= 0.88);

            if typing || edge {
                slot.contact = Contact::Rejected;
            } else if thumb && slot.contact == Contact::Finger {
                slot.contact = Contact::Thumb;
            }

            slot.start_x = slot.x;
            slot.last_x = slot.x;
            slot.last_y = slot.y;
        }
    }

    fn change_fingers(&mut self, count: usize, time_us: u64, out: &mut impl FnMut(Event)) {
        let previous = self.fingers;

        self.end_mode(count > previous, out);

        if count > previous {
            self.tap.fingers(previous == 0, count, time_us);
            if self.clicked_this_frame || self.clicks.iter().any(Option::is_some) {
                self.tap.spend();
            }
        }

        if count == 1 && previous == 0 {
            self.drag.touch(self.settings, time_us, out);
        } else if count > 1 {
            self.drag.release(out);
        } else if count == 0 {
            let button = self.tap.lifted(self.settings.tap, time_us);
            self.drag.lift(self.settings, time_us, button, out);
        }

        self.slots.reset_reference();
        self.fingers = count;
        self.start_mode(count, out);
    }
}
