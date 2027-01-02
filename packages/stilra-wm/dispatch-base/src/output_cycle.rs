//! What a change of the output set does: plugging, placing, scaling and the `output` blocks of
//! the config.

use crate::State;

pub mod hotplug;
pub mod relayout;
pub mod scale;
pub mod settings;
pub mod size;

/// What an output change asks of the composition root.
pub trait OutputEffects {
    /// Sends pointer focus to whatever is at `(x, y)` now.
    fn repoint(state: &mut State, x: f64, y: f64);
    fn cancel_window_drag(state: &mut State, id: u32);
    /// The lock screen has other outputs to cover.
    fn lock_outputs_changed(state: &mut State);
    /// Ends the power control of an output that left.
    fn forget_output_power(state: &mut State, id: u32);
    fn announce_primary_output(state: &mut State);
}
