pub(crate) use wm_lifecycle::pass::*;

#[cfg(feature = "unit-tests")]
mod tests;

/// The table `State::new` takes: the entries only the compositor can write.
pub(crate) const HOOKS: wm_state::ArrangeHooks =
    wm_input_ops::hooks::hooks(crate::profile::issue::hotkey, test_flush, test_pending);

fn test_flush(_state: &mut crate::state::State) {
    #[cfg(feature = "testing")]
    crate::handlers::test_control::HandlersTestControlState::flush_test_control(_state);
}

fn test_pending(_state: &crate::state::State) -> bool {
    #[cfg(feature = "testing")]
    return crate::handlers::test_control::HandlersTestControlState::has_test_control_pending(
        _state,
    );
    #[cfg(not(feature = "testing"))]
    false
}
