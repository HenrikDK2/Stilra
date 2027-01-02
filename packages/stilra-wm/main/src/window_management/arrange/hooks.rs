pub(crate) const HOOKS: wm_state::ArrangeHooks =
    wm_input_ops::hooks::hooks(crate::profile::issue::hotkey);

#[cfg(feature = "unit-tests")]
pub(crate) mod tests;
