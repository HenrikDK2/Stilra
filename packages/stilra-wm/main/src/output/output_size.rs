//! Changing the output size or the output set while running, in
//! `wm_dispatch_base::output_cycle::size`.
use crate::output::effects::Effects;
use crate::state::State;
use wm_dispatch_base::output_cycle::size;

/// The KMS output came back, possibly on another monitor.
pub fn display_replaced(state: &mut State, id: u32, size: (i32, i32), refresh_mhz: i32) {
    size::display_replaced::<Effects>(state, id, size, refresh_mhz);
}

#[cfg(feature = "unit-tests")]
pub fn sync_output_monitors(state: &mut State) {
    size::sync_output_monitors::<Effects>(state);
}

#[cfg(feature = "unit-tests")]
pub fn outputs_changed(state: &mut State) {
    size::outputs_changed::<Effects>(state);
}
