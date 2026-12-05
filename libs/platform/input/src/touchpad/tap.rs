//! Tap detection: a short touch without travel is a click.

use crate::codes::*;
use crate::{Event, Settings};

/// Longest touch that still taps.
const TAP_MAX_US: u64 = 200_000;
/// Travel beyond this is a move, not a tap.
const TAP_MAX_TRAVEL_MM: f64 = 2.0;

/// One touch sequence, from the first finger down to the last up.
#[derive(Debug, Default)]
pub(super) struct Tap {
    start_us: u64,
    most_fingers: usize,
    travel_mm: f64,
    /// A click, scroll or gesture already used this sequence.
    spent: bool,
}

impl Tap {
    /// Fingers went up to `count`; `first` starts a new sequence.
    pub fn fingers(&mut self, first: bool, count: usize, time_us: u64) {
        if first {
            *self = Self {
                start_us: time_us,
                ..Self::default()
            };
        }

        self.most_fingers = self.most_fingers.max(count);
    }

    pub fn travel(&mut self, millimetres: f64) {
        self.travel_mm += millimetres;
    }

    pub fn spend(&mut self) {
        self.spent = true;
    }

    /// All fingers are up: the button a tap clicks, if it was one.
    pub fn lifted(&mut self, enabled: bool, time_us: u64) -> Option<u16> {
        let quick = time_us.saturating_sub(self.start_us) <= TAP_MAX_US;
        let still = self.travel_mm <= TAP_MAX_TRAVEL_MM;
        let spent = std::mem::replace(&mut self.spent, true);

        if !enabled || spent || !quick || !still {
            return None;
        }

        match self.most_fingers {
            1 => Some(BTN_LEFT),
            2 => Some(BTN_RIGHT),
            3 => Some(BTN_MIDDLE),
            _ => None,
        }
    }
}

#[derive(Debug, Default)]
pub(super) enum Drag {
    #[default]
    Idle,
    Armed(u64),
    Active,
    Locked,
}

impl Drag {
    pub fn held(&self) -> bool {
        matches!(self, Self::Active | Self::Locked)
    }

    pub fn touch(&mut self, settings: Settings, time: u64, out: &mut impl FnMut(Event)) {
        match std::mem::take(self) {
            Self::Armed(at) if settings.tap_drag && time.saturating_sub(at) <= TAP_MAX_US => {
                button(true, out);
                *self = Self::Active;
            }
            Self::Locked => *self = Self::Locked,
            _ => {}
        }
    }

    pub fn lift(
        &mut self,
        settings: Settings,
        time: u64,
        tap: Option<u16>,
        out: &mut impl FnMut(Event),
    ) {
        match std::mem::take(self) {
            Self::Active if settings.drag_lock => *self = Self::Locked,
            Self::Locked if tap.is_none() => *self = Self::Locked,
            Self::Active | Self::Locked => button(false, out),
            _ => {
                if let Some(code) = tap {
                    out(Event::Button { code, down: true });
                    out(Event::Button { code, down: false });

                    if code == BTN_LEFT && settings.tap_drag {
                        *self = Self::Armed(time);
                    }
                }
            }
        }
    }

    pub fn release(&mut self, out: &mut impl FnMut(Event)) {
        if std::mem::take(self).held() {
            button(false, out);
        }
    }
}

fn button(down: bool, out: &mut impl FnMut(Event)) {
    out(Event::Button {
        code: BTN_LEFT,
        down,
    });
}
