use crate::SeatHost;
use crate::seat::Seat;

use wayland_server::protocol::wl_pointer::ButtonState;
use wm_state::State;

impl<H: SeatHost> Seat<'_, H> {
    pub fn release_pressed(&mut self, slot: usize, state: &mut State) {
        self.forget_routed(slot, state);

        let time = (stilra_sys::time::monotonic_ns() / 1_000_000) as u32;

        let input = self.inputs[slot]
            .as_mut()
            .expect("the released slot holds its device");

        let keys = &mut input.keys;
        for code in keys.release(&mut self.held) {
            match code {
                272..=279 => H::pointer_button(state, time, code as u32, ButtonState::Released),
                59..=68 => {
                    self.vt_keys &= !(1 << (code - 59));

                    if state.seat.pressed[code] {
                        H::key(state, time, code as u32, false);
                    }
                }
                87..=88 => {
                    self.vt_keys &= !(1 << (code - 77));

                    if state.seat.pressed[code] {
                        H::key(state, time, code as u32, false);
                    }
                }
                _ if state.seat.pressed[code] => H::key(state, time, code as u32, false),
                _ => {}
            }
        }
    }
}
