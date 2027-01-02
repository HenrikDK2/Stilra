use crate::SeatHost;
use crate::seat::Seat;
use wm_core_api::trace::InputId;
use wm_state::State;
use wm_trace_model::Event;

impl<H: SeatHost> Seat<'_, H> {
    /// A Ctrl+Alt+Fn VT switch key; `true` when the key was consumed.
    pub fn vt_key(
        &mut self,
        code: u16,
        (down, ctrl_alt): (bool, bool),
        id: InputId,
        state: &mut State,
    ) -> bool {
        if !matches!(code, 59..=68 | 87..=88) {
            return false;
        }

        let vt = if code <= 68 { code - 58 } else { code - 76 };
        let bit = 1 << (vt - 1);

        if down && ctrl_alt {
            state.trace.push(Event::Key(id, true));
            H::note_vt_switch();
            self.vt_keys |= bit;
            stilra_log::info!("logind", vt = vt, "switch VT");
            let result = self.devices.borrow_mut().seat.switch_vt(vt.into());

            if let Err(error) = result {
                stilra_log::warn!("logind", vt = vt, "VT failed: {error}");
            }

            return true;
        }

        if !down && self.vt_keys & bit != 0 {
            state.trace.push(Event::Key(id, false));
            self.vt_keys &= !bit;
            return true;
        }

        false
    }
}
