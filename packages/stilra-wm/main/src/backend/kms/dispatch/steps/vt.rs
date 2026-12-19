use crate::backend::kms::Session;
use crate::{state::State, trace::Event};
use wm_core::trace::InputId;

impl Session<'_> {
    /// A Ctrl+Alt+Fn VT switch key; `true` when the key was consumed.
    pub(super) fn vt_key(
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
            wm_profile_report::frames::gauges::request(
                wm_profile_report::frames::gauges::VT_SWITCH,
            );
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
