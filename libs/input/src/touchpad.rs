//! Touchpad: multitouch frames to motion, taps, clicks, scrolling and gestures.

mod modes;
mod slots;
mod tap;

use crate::{Accel, Event, Raw, Settings, codes::*};
use modes::Mode;
use slots::Slots;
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
    mode: Mode,
    /// Live fingers at the last frame.
    fingers: usize,
    last_frame_us: u64,
    typing_until_us: u64,
    /// Button a physical click pressed, to release the same one.
    click: Option<u16>,
}

impl Touchpad {
    /// `width` is the X axis maximum; resolutions are units per millimetre.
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
            mode: Mode::Idle,
            fingers: 0,
            last_frame_us: 0,
            typing_until_us: 0,
            click: None,
        }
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
            (EV_ABS, code) => self.slots.absolute(code, raw.value),
            (EV_KEY, BTN_LEFT) => self.click(raw.value, out),
            (EV_KEY, code @ (BTN_RIGHT | BTN_MIDDLE)) if raw.value != 2 => out(Event::Button {
                code,
                down: raw.value == 1,
            }),
            (EV_SYN, SYN_REPORT) => self.frame(raw.time_us, out),
            _ => {}
        }
    }

    /// A physical press picks the button by finger count; release undoes it.
    fn click(&mut self, value: i32, out: &mut impl FnMut(Event)) {
        match (value, self.click) {
            (1, None) => {
                let code = match self.fingers {
                    2 => BTN_RIGHT,
                    3 => BTN_MIDDLE,
                    _ => BTN_LEFT,
                };

                self.click = Some(code);
                self.tap.spend();
                out(Event::Button { code, down: true });
            }
            (0, Some(code)) => {
                self.click = None;
                out(Event::Button { code, down: false });
            }
            _ => {}
        }
    }

    fn frame(&mut self, time_us: u64, out: &mut impl FnMut(Event)) {
        let elapsed = time_us.saturating_sub(self.last_frame_us);
        self.last_frame_us = time_us;
        self.reject_palms(time_us);

        let count = self.slots.live().count();

        if count != self.fingers {
            self.change_fingers(count, time_us, out);
        }

        self.update(elapsed.min(LONGEST_FRAME_US), out);
        self.slots.reset_reference();

        for slot in &mut self.slots.items {
            slot.fresh = false;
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

            slot.palm |= typing || edge;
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
        }

        if count == 0
            && let Some(code) = self.tap.lifted(self.settings.tap, time_us)
        {
            out(Event::Button { code, down: true });
            out(Event::Button { code, down: false });
        }

        self.slots.reset_reference();
        self.fingers = count;
        self.start_mode(count, out);
    }
}
