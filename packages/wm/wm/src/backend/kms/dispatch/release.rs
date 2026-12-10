use crate::{backend::kms::Session, state::State};
use wayland_server::protocol::wl_pointer::ButtonState;

impl Session<'_> {
    pub(in crate::backend::kms) fn release_pressed(&mut self, slot: usize, s: &mut State) {
        self.forget_routed(slot, s);

        let time = (stilra_sys::time::monotonic_ns() / 1_000_000) as u32;

        for (code, down) in self.inputs[slot]
            .as_mut()
            .unwrap()
            .pressed
            .iter_mut()
            .enumerate()
        {
            if !std::mem::take(down) {
                continue;
            }

            self.held[code] -= 1;

            if self.held[code] != 0 {
                continue;
            }

            match code {
                272..=279 => s.pointer_button(time, code as u32, ButtonState::Released),
                59..=68 => {
                    self.vt_keys &= !(1 << (code - 59));

                    if s.seat.pressed[code] {
                        s.key(time, code as u32, false);
                    }
                }
                87..=88 => {
                    self.vt_keys &= !(1 << (code - 77));

                    if s.seat.pressed[code] {
                        s.key(time, code as u32, false);
                    }
                }
                _ if s.seat.pressed[code] => s.key(time, code as u32, false),
                _ => {}
            }
        }
    }
}
