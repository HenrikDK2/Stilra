//! What `State` carries so the layers below can ask for an arrange or a report.

use crate::focus::FocusStateApi;
use wm_state::{ArrangeHooks, State};
use wm_window_ops::arrange::ArrangeState;

/// The table for `State::new`; the arguments are the entries only the compositor can write.
pub const fn hooks(
    issue_report: fn(&mut State),
    test_flush: fn(&mut State),
    test_pending: fn(&State) -> bool,
) -> ArrangeHooks {
    ArrangeHooks {
        full: <State as ArrangeState>::arrange,
        focus: <State as ArrangeState>::arrange_focus_only,
        change_focus: <State as FocusStateApi>::change_focus,
        output_id: wm_dispatch_base::output_globals::output_id,
        issue_report,
        test_flush,
        test_pending,
    }
}
