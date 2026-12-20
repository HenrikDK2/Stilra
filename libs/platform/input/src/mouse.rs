//! Mouse: relative motion, buttons and wheels.

use crate::{Accel, Event, Raw, ScrollMethod, Settings, codes::*};

/// Pixels one wheel detent scrolls.
pub const WHEEL_PX_PER_DETENT: f64 = 10.0;
/// Pixels one device unit scrolls while the scroll button is held.
const BUTTON_SCROLL_PX_PER_UNIT: f64 = 1.0;
/// Longest frame gap that counts for speed.
const LONGEST_FRAME_US: u64 = 100_000;

/// Decodes one mouse.
///
/// ```text
/// use stilra_input::{Event, Mouse, Raw, Settings, codes::*};
///
/// let mut mouse = Mouse::new(Settings::mouse());
/// let mut events = Vec::new();
/// let mut feed = |kind, code, value| {
///     mouse.event(Raw { time_us: 8_000, kind, code, value }, &mut |e| events.push(e));
/// };
///
/// feed(EV_REL, REL_X, 5);
/// feed(EV_SYN, SYN_REPORT, 0);
/// assert_eq!(events, [Event::Motion { dx: 5.0, dy: 0.0, unaccelerated: (5.0, 0.0) }]);
/// ```
pub struct Mouse {
    settings: Settings,
    accel: Accel,
    /// Motion since the last frame, in device units.
    pending: (i32, i32),
    absolute: Option<[crate::touchscreen::Range; 2]>,
    position: [f64; 2],
    absolute_changed: bool,
    // Per-axis legacy detents and optional high-resolution units in this report.
    wheel_axes: [(i32, Option<i32>); 2],
    last_frame_us: u64,
    scroll_button_down: bool,
    scrolling: bool,
    /// A missing mask means the decoder is waiting for the resync report.
    buttons: Option<u8>,
}

impl Mouse {
    pub fn new(settings: Settings) -> Self {
        Self {
            settings,
            accel: Accel::new(settings.profile, settings.speed),
            pending: (0, 0),
            absolute: None,
            position: [0.0; 2],
            absolute_changed: false,
            wheel_axes: Default::default(),
            last_frame_us: 0,
            scroll_button_down: false,
            scrolling: false,
            buttons: Some(0),
        }
    }

    pub fn with_absolute_axes(mut self, axes: [crate::touchscreen::Range; 2]) -> Self {
        self.absolute = Some(axes);
        self
    }

    pub fn configure(&mut self, settings: Settings) {
        self.settings = settings;
        self.accel = Accel::new(settings.profile, settings.speed);
    }

    /// Discards an interrupted frame and scroll gesture, keeping device geometry.
    pub fn reset(&mut self, out: &mut impl FnMut(Event)) {
        self.buttons = Some(0);
        self.pending = (0, 0);
        self.absolute_changed = false;
        self.wheel_axes = Default::default();
        self.last_frame_us = 0;
        self.scroll_button_down = false;
        if std::mem::take(&mut self.scrolling) {
            out(Event::ScrollEnd);
        }
        self.accel = Accel::new(self.settings.profile, self.settings.speed);
    }

    pub fn event(&mut self, raw: Raw, out: &mut impl FnMut(Event)) {
        match (raw.kind, raw.code) {
            (EV_SYN, SYN_DROPPED) => {
                let held = self.buttons.unwrap_or_default();
                self.reset(out);
                self.buttons = None;
                for code in BTN_LEFT..=BTN_TASK {
                    if held & (1 << (code - BTN_LEFT)) != 0 {
                        out(Event::Button { code, down: false });
                    }
                }
            }
            (EV_SYN, SYN_REPORT) if self.buttons.is_none() => self.buttons = Some(0),
            _ if self.buttons.is_none() => {}
            (EV_ABS, code @ (ABS_X | ABS_Y)) => {
                if let Some(axes) = self.absolute {
                    let index = usize::from(code == ABS_Y);
                    self.position[index] = axes[index].normalize(raw.value);
                    self.absolute_changed = true;
                }
            }
            (EV_REL, REL_X) => self.pending.0 = self.pending.0.saturating_add(raw.value),
            (EV_REL, REL_Y) => self.pending.1 = self.pending.1.saturating_add(raw.value),
            (EV_REL, code @ (REL_WHEEL | REL_HWHEEL)) => {
                let axis = &mut self.wheel_axes[usize::from(code == REL_WHEEL)];
                axis.0 = axis.0.saturating_add(raw.value);
            }
            (EV_REL, code @ (REL_WHEEL_HI_RES | REL_HWHEEL_HI_RES)) => {
                let axis = &mut self.wheel_axes[usize::from(code == REL_WHEEL_HI_RES)];
                let total = axis.1.get_or_insert(0);
                *total = total.saturating_add(raw.value);
            }
            (EV_KEY, code @ BTN_LEFT..=BTN_TASK) if raw.value != 2 => {
                self.button(code, raw.value == 1, out)
            }
            (EV_SYN, SYN_REPORT) => self.frame(raw.time_us, out),
            _ => {}
        }
    }

    fn wheel(&mut self, dx: f64, dy: f64, out: &mut impl FnMut(Event)) {
        let direction = if self.settings.scroll.natural {
            -1.0
        } else {
            1.0
        };

        out(Event::Wheel {
            dx: dx * WHEEL_PX_PER_DETENT * direction,
            dy: dy * WHEEL_PX_PER_DETENT * direction,
        });
    }

    fn button(&mut self, code: u16, down: bool, out: &mut impl FnMut(Event)) {
        let mask = 1 << (code - BTN_LEFT);
        let Some(buttons) = &mut self.buttons else {
            return;
        };
        if (*buttons & mask != 0) == down {
            return;
        }
        *buttons ^= mask;
        let scroll_button = code == BTN_MIDDLE
            && (self.scroll_button_down
                || self.settings.scroll.method == ScrollMethod::OnButtonDown);

        if scroll_button {
            self.scroll_button_down = down;

            if !down && std::mem::take(&mut self.scrolling) {
                out(Event::ScrollEnd);
            }
        }

        out(Event::Button { code, down });
    }

    fn frame(&mut self, time_us: u64, out: &mut impl FnMut(Event)) {
        if std::mem::take(&mut self.absolute_changed) {
            let [x, y] = self.position;
            out(Event::AbsoluteMotion { x, y });
        }

        let [horizontal, vertical] = std::mem::take(&mut self.wheel_axes)
            .map(|(legacy, precise)| precise.map_or(f64::from(legacy), |v| f64::from(v) / 120.0));
        if horizontal != 0.0 || vertical != 0.0 {
            self.wheel(horizontal, -vertical, out);
        }

        let elapsed = time_us.saturating_sub(self.last_frame_us);
        self.last_frame_us = time_us;

        let (dx, dy) = std::mem::take(&mut self.pending);

        if dx == 0 && dy == 0 {
            return;
        }

        if self.scroll_button_down {
            self.scrolling = true;

            let direction = if self.settings.scroll.natural {
                -1.0
            } else {
                1.0
            };

            out(Event::Scroll {
                dx: f64::from(dx) * BUTTON_SCROLL_PX_PER_UNIT * direction,
                dy: f64::from(dy) * BUTTON_SCROLL_PX_PER_UNIT * direction,
            });
            return;
        }

        let unaccelerated = (f64::from(dx), f64::from(dy));
        let (dx, dy) = self.accel.apply(
            unaccelerated.0,
            unaccelerated.1,
            elapsed.min(LONGEST_FRAME_US),
        );

        out(Event::Motion {
            dx,
            dy,
            unaccelerated,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_ends_scrolling_without_flushing_an_interrupted_frame() {
        let mut settings = Settings::mouse();
        settings.scroll.method = ScrollMethod::OnButtonDown;
        let mut mouse = Mouse::new(settings);
        for (kind, code, value) in [
            (EV_KEY, BTN_MIDDLE, 1),
            (EV_REL, REL_Y, 5),
            (EV_SYN, SYN_REPORT, 0),
            (EV_REL, REL_X, 9),
            (EV_REL, REL_WHEEL, 1),
        ] {
            mouse.event(
                Raw {
                    kind,
                    code,
                    value,
                    time_us: 8_000,
                },
                &mut |_| {},
            );
        }
        let mut events = Vec::new();
        mouse.reset(&mut |event| events.push(event));
        mouse.event(
            Raw {
                kind: EV_SYN,
                code: SYN_REPORT,
                time_us: 16_000,
                ..Raw::default()
            },
            &mut |event| events.push(event),
        );
        assert_eq!(events, [Event::ScrollEnd]);
    }

    #[test]
    fn button_scrolling_closes_the_immediate_button_press() {
        for motion in [false, true] {
            let mut settings = Settings::mouse();
            settings.scroll.method = ScrollMethod::OnButtonDown;
            let mut mouse = Mouse::new(settings);
            let mut events = Vec::new();
            let mut feed = |kind, code, value| {
                mouse.event(
                    Raw {
                        kind,
                        code,
                        value,
                        time_us: 8_000,
                    },
                    &mut |event| events.push(event),
                );
            };
            feed(EV_KEY, BTN_MIDDLE, 1);
            if motion {
                feed(EV_REL, REL_Y, 5);
                feed(EV_SYN, SYN_REPORT, 0);
            }
            feed(EV_KEY, BTN_MIDDLE, 0);
            let mut expected = vec![Event::Button {
                code: BTN_MIDDLE,
                down: true,
            }];
            if motion {
                expected.push(Event::Scroll { dx: 0.0, dy: 5.0 });
                expected.push(Event::ScrollEnd);
            }
            expected.push(Event::Button {
                code: BTN_MIDDLE,
                down: false,
            });
            assert_eq!(events, expected);
        }
    }

    #[test]
    fn hostile_rel_values_saturate_instead_of_overflowing() {
        let mut mouse = Mouse::new(Settings::mouse());
        let mut sink = |_| {};

        for code in [REL_X, REL_Y, REL_WHEEL, REL_WHEEL_HI_RES] {
            for _ in 0..2 {
                let raw = Raw {
                    kind: EV_REL,
                    code,
                    value: i32::MAX,
                    ..Raw::default()
                };

                mouse.event(raw, &mut sink);
            }
        }

        assert_eq!(mouse.pending, (i32::MAX, i32::MAX));
    }
}
