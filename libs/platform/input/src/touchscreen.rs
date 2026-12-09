//! Touchscreen: multitouch frames to touch points in the 0..1 square.

use crate::{Event, Raw, codes::*};

/// Contacts tracked at once; further slots are ignored.
const MAX_SLOTS: usize = 32;
const SYN_DROPPED: u16 = 3;
const BTN_TOUCH: u16 = 0x14a;

/// Axis range of one direction, in device units.
#[derive(Debug, Clone, Copy)]
pub struct Range {
    pub minimum: i32,
    pub maximum: i32,
}

impl Range {
    pub(crate) fn normalize(self, value: i32) -> f64 {
        let span = (f64::from(self.maximum) - f64::from(self.minimum)).max(1.0);

        ((f64::from(value) - f64::from(self.minimum)) / span).clamp(0.0, 1.0)
    }
}

#[derive(Debug, Clone, Copy, Default)]
enum Transition {
    #[default]
    None,
    Down,
    Up,
    Tap,
    Replace,
}

#[derive(Debug, Clone, Copy, Default)]
struct Contact {
    active: bool,
    transition: Transition,
    moved: bool,
    x: i32,
    y: i32,
}

/// Decodes one touchscreen.
///
/// Feed every record through [`Touchscreen::event`]; touch events come out at
/// frame ends (`SYN_REPORT`), positions normalized to the screen.
///
/// ```text
/// use stilra_input::{Event, Raw, Touchscreen, codes::*, touchscreen::Range};
///
/// let range = Range { minimum: 0, maximum: 1000 };
/// let mut screen = Touchscreen::new(range, range);
/// let mut events = Vec::new();
/// let mut feed = |kind, code, value| {
///     screen.event(Raw { time_us: 0, kind, code, value }, &mut |e| events.push(e));
/// };
///
/// feed(EV_ABS, ABS_MT_TRACKING_ID, 7);
/// feed(EV_ABS, ABS_MT_POSITION_X, 500);
/// feed(EV_ABS, ABS_MT_POSITION_Y, 250);
/// feed(EV_SYN, SYN_REPORT, 0);
/// assert_eq!(events[0], Event::TouchDown { slot: 0, x: 0.5, y: 0.25 });
/// ```
pub struct Touchscreen {
    x: Range,
    y: Range,
    contacts: [Contact; MAX_SLOTS],
    current: Option<usize>,
    single: bool,
    dropped: bool,
}

impl Touchscreen {
    pub fn new(x: Range, y: Range) -> Self {
        Self {
            x,
            y,
            contacts: [Contact::default(); MAX_SLOTS],
            current: Some(0),
            single: false,
            dropped: false,
        }
    }

    pub fn single_touch(x: Range, y: Range) -> Self {
        Self {
            single: true,
            ..Self::new(x, y)
        }
    }

    pub fn event(&mut self, raw: Raw, out: &mut impl FnMut(Event)) {
        match (raw.kind, raw.code) {
            (EV_SYN, SYN_DROPPED) => {
                self.contacts.fill(Contact::default());
                self.dropped = true;
                out(Event::TouchCancel);
            }
            (EV_SYN, SYN_REPORT) if self.dropped => self.dropped = false,
            _ if self.dropped => {}
            (EV_KEY, BTN_TOUCH) if self.single => {
                self.absolute(ABS_MT_TRACKING_ID, if raw.value == 0 { -1 } else { 0 });
            }
            (EV_ABS, ABS_X) if self.single => self.absolute(ABS_MT_POSITION_X, raw.value),
            (EV_ABS, ABS_Y) if self.single => self.absolute(ABS_MT_POSITION_Y, raw.value),
            (EV_ABS, _) => self.absolute(raw.code, raw.value),
            (EV_SYN, SYN_REPORT) => self.frame(out),
            _ => {}
        }
    }

    fn absolute(&mut self, code: u16, value: i32) {
        if code == ABS_MT_SLOT {
            self.current = usize::try_from(value).ok().filter(|&slot| slot < MAX_SLOTS);

            return;
        }

        let Some(contact) = self.current.map(|index| &mut self.contacts[index]) else {
            return;
        };

        match code {
            ABS_MT_TRACKING_ID if value >= 0 => {
                contact.transition =
                    if contact.active || matches!(contact.transition, Transition::Up) {
                        Transition::Replace
                    } else {
                        Transition::Down
                    };
                contact.active = true;
            }
            ABS_MT_TRACKING_ID if contact.active => {
                contact.transition = if matches!(contact.transition, Transition::Down) {
                    Transition::Tap
                } else {
                    Transition::Up
                };
                contact.active = false;
            }
            ABS_MT_POSITION_X => {
                contact.x = value;
                contact.moved = true;
            }
            ABS_MT_POSITION_Y => {
                contact.y = value;
                contact.moved = true;
            }
            _ => {}
        }
    }

    fn frame(&mut self, out: &mut impl FnMut(Event)) {
        let mut any = false;

        for (index, contact) in self.contacts.iter_mut().enumerate() {
            let slot = index as u32;

            let transition = std::mem::take(&mut contact.transition);

            if matches!(transition, Transition::Up | Transition::Replace) {
                out(Event::TouchUp { slot });
                any = true;
            }

            if matches!(
                transition,
                Transition::Down | Transition::Tap | Transition::Replace
            ) {
                let (x, y) = (self.x.normalize(contact.x), self.y.normalize(contact.y));
                out(Event::TouchDown { slot, x, y });
                any = true;
            } else if contact.moved && contact.active {
                let (x, y) = (self.x.normalize(contact.x), self.y.normalize(contact.y));
                out(Event::TouchMotion { slot, x, y });
                any = true;
            }

            if matches!(transition, Transition::Tap) {
                out(Event::TouchUp { slot });
                any = true;
            }

            contact.moved = false;
        }

        if any {
            out(Event::TouchFrame);
        }
    }
}
