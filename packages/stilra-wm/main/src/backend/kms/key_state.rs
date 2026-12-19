//! Per-device evdev state, aggregated over the seat. The first press and last
//! release of the same key on different keyboards are the only delivered edges.
use stilra_input::codes::{BTN_LEFT, BTN_TASK, EV_KEY, EV_SYN, SYN_DROPPED, SYN_REPORT};
use stilra_sys_display::evdev::{InputEvent, KEY_COUNT, keyboard_code};

pub(super) type Held = [u32; KEY_COUNT];

pub(super) struct KeyState {
    pressed: [bool; KEY_COUNT],
    dropped: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Record {
    Ignore,
    Resync,
    Dispatch,
}

const MODIFIER_CODES: [usize; 8] = [29, 97, 56, 100, 42, 54, 125, 126];

impl KeyState {
    #[cfg(feature = "unit-tests")]
    pub fn new(keys: &[u8; KEY_COUNT / 8], held: &mut Held) -> Self {
        Self::from_device(keys, held).0
    }

    /// Initializes per-device key state and returns modifier codes that transitioned
    /// `held` from 0 to 1 so the caller can synchronize compositor modifier state.
    pub fn from_device(keys: &[u8; KEY_COUNT / 8], held: &mut Held) -> (Self, Vec<usize>) {
        let mut pressed = [false; KEY_COUNT];
        let mut newly_held = Vec::new();
        for code in MODIFIER_CODES {
            let down = keys[code / 8] & (1 << (code % 8)) != 0;
            pressed[code] = down;
            if down {
                held[code] += 1;
                if held[code] == 1 {
                    newly_held.push(code);
                }
            }
        }

        (
            Self {
                pressed,
                dropped: false,
            },
            newly_held,
        )
    }

    pub fn dropped(&self) -> bool {
        self.dropped
    }

    /// Ignore the partial frame after a kernel overflow, then release every
    /// held key and routed button at the next report.
    pub fn record(&mut self, event: &InputEvent) -> Record {
        match (event.kind, event.code) {
            (EV_SYN, SYN_DROPPED) => {
                self.dropped = true;
                Record::Ignore
            }
            (EV_SYN, SYN_REPORT) if self.dropped => {
                self.dropped = false;
                Record::Resync
            }
            _ if self.dropped => Record::Ignore,
            _ => Record::Dispatch,
        }
    }

    pub fn transition(&mut self, event: &InputEvent, held: &mut Held) -> bool {
        if event.kind != EV_KEY
            || !matches!(event.value, 0 | 1)
            || !(keyboard_code(event.code) || (BTN_LEFT..=BTN_TASK).contains(&event.code))
        {
            return false;
        }

        let code = usize::from(event.code);
        let down = event.value == 1;
        if std::mem::replace(&mut self.pressed[code], down) == down {
            return false;
        }

        if down {
            held[code] += 1;
        } else {
            held[code] -= 1;
        }

        held[code] == u32::from(down)
    }

    pub fn release<'a>(&'a mut self, held: &'a mut Held) -> impl Iterator<Item = usize> + 'a {
        self.pressed
            .iter_mut()
            .enumerate()
            .filter_map(move |(code, down)| {
                if !std::mem::take(down) {
                    return None;
                }

                held[code] -= 1;
                (held[code] == 0).then_some(code)
            })
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;

    fn event(kind: u16, code: u16, value: i32) -> InputEvent {
        InputEvent {
            kind,
            code,
            value,
            ..InputEvent::default()
        }
    }

    #[stilra_unit::test]
    fn extended_keys_resync_without_releasing_another_keyboards_key() {
        let mut held = [0; KEY_COUNT];
        let mut one = KeyState::new(&[0; KEY_COUNT / 8], &mut held);
        let mut two = KeyState::new(&[0; KEY_COUNT / 8], &mut held);
        let first = event(EV_KEY, 0x290, 1);
        let second = event(EV_KEY, 0x2bc, 1);
        assert!(one.transition(&first, &mut held));
        assert!(!one.transition(&first, &mut held));
        assert!(!two.transition(&first, &mut held));
        assert!(one.transition(&second, &mut held));

        assert_eq!(one.record(&event(EV_SYN, SYN_DROPPED, 0)), Record::Ignore);
        assert_eq!(one.record(&event(EV_KEY, 0x290, 0)), Record::Ignore);
        assert_eq!(one.record(&event(EV_SYN, SYN_REPORT, 0)), Record::Resync);
        assert_eq!(one.release(&mut held).collect::<Vec<_>>(), [0x2bc]);
        assert!(one.release(&mut held).next().is_none());
        assert_eq!(one.record(&second), Record::Dispatch);
        assert!(one.transition(&second, &mut held));
        assert!(one.transition(&event(EV_KEY, 0x2bc, 0), &mut held));
        assert_eq!(two.release(&mut held).collect::<Vec<_>>(), [0x290]);
        assert!(held.iter().all(|count| *count == 0));
    }

    #[stilra_unit::test]
    fn out_of_range_controller_and_repeat_records_do_not_enter_the_seat() {
        let mut held = [0; KEY_COUNT];
        let mut keys = KeyState::new(&[0; KEY_COUNT / 8], &mut held);
        for code in [0x100, 0x120, 0x130, 0x14b, 0x220, 0x2c0, u16::MAX] {
            assert!(!keys.transition(&event(EV_KEY, code, 1), &mut held));
        }
        assert!(!keys.transition(&event(EV_KEY, 0x290, 2), &mut held));
        assert!(!keys.transition(&event(EV_KEY, 0x290, 0), &mut held));
        assert!(keys.release(&mut held).next().is_none());
    }

    #[stilra_unit::test]
    fn from_device_reports_newly_held_modifiers_once() {
        let mut held = [0; KEY_COUNT];
        let mut bitmap = [0u8; KEY_COUNT / 8];
        // Left Ctrl (29) and Left Alt (56) held across VT switch.
        bitmap[29 / 8] |= 1 << (29 % 8);
        bitmap[56 / 8] |= 1 << (56 % 8);

        let (_first, newly_held) = KeyState::from_device(&bitmap, &mut held);
        assert_eq!(newly_held, vec![29, 56]);
        assert_eq!(held[29], 1);
        assert_eq!(held[56], 1);

        // Second keyboard with the same modifiers held does not re-emit press edges.
        let (_second, second_edges) = KeyState::from_device(&bitmap, &mut held);
        assert!(second_edges.is_empty());
        assert_eq!(held[29], 2);
    }
}
