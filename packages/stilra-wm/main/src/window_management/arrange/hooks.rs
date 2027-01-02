//! What `State` carries so the layers below can ask for an arrange.

use crate::state::State;
use crate::window_management::arrange::ArrangeState;

pub(crate) const HOOKS: wm_state::ArrangeHooks = wm_state::ArrangeHooks {
    full: <State as ArrangeState>::arrange,
    focus: <State as ArrangeState>::arrange_focus_only,
    output_id: crate::output::outputs::output_id,
};

#[cfg(feature = "unit-tests")]
pub(crate) mod tests;
