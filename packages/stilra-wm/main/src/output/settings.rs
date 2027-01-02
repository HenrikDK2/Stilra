//! The `output` blocks of the config, applied in `wm_dispatch_base::output_cycle::settings`.
use crate::output::effects::Effects;
use crate::state::State;
use wm_core::config::{Config, NamedOutput};
use wm_dispatch_base::output_cycle::settings;

/// Applies the `output` blocks of a reloaded config.
pub fn reload_outputs(state: &mut State, config: &Config) {
    settings::reload_outputs::<Effects>(state, config);
}

/// Changes the output `id` until the `output` blocks of the config change.
pub(crate) fn change_output(state: &mut State, id: u32, change: NamedOutput) {
    settings::change_output::<Effects>(state, id, change);
}
