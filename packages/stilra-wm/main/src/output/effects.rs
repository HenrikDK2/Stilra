//! What `wm_dispatch_base::output_cycle` asks of the composition root.
use crate::handlers::desktop::panel::primary::PanelPrimaryState as _;
use crate::handlers::output::output_power::forget_output_power;
use crate::handlers::session::session_lock::presented::lock_outputs_changed;
use crate::state::State;
use wm_dispatch_base::output_cycle::OutputEffects;
use wm_input_ops::pointer::motion::PointerMotionState as _;
use wm_window_ops::drag::DragState as _;

pub struct Effects;

impl OutputEffects for Effects {
    fn repoint(state: &mut State, x: f64, y: f64) {
        state.repoint(0, x, y);
    }

    fn cancel_window_drag(state: &mut State, id: u32) {
        state.cancel_window_drag(id);
    }

    fn lock_outputs_changed(state: &mut State) {
        lock_outputs_changed(state);
    }

    fn forget_output_power(state: &mut State, id: u32) {
        forget_output_power(state, id);
    }

    fn announce_primary_output(state: &mut State) {
        state.announce_primary_output();
    }
}
