use crate::input::focus::FocusStateApi as _;
use crate::input::ownership::OwnershipStateApi as _;
use crate::{backend::kms::Seat, state::State};
use wayland_server::protocol::wl_pointer::ButtonState;

impl Seat<'_> {
    pub(in crate::backend::kms) fn release_pressed(&mut self, slot: usize, state: &mut State) {
        self.forget_routed(slot, state);

        let time = (stilra_sys::time::monotonic_ns() / 1_000_000) as u32;

        let keys = &mut self.inputs[slot].as_mut().unwrap().keys;
        for code in keys.release(&mut self.held) {
            match code {
                272..=279 => state.pointer_button(time, code as u32, ButtonState::Released),
                59..=68 => {
                    self.vt_keys &= !(1 << (code - 59));

                    if state.seat.pressed[code] {
                        state.key(time, code as u32, false);
                    }
                }
                87..=88 => {
                    self.vt_keys &= !(1 << (code - 77));

                    if state.seat.pressed[code] {
                        state.key(time, code as u32, false);
                    }
                }
                _ if state.seat.pressed[code] => state.key(time, code as u32, false),
                _ => {}
            }
        }
    }
}
