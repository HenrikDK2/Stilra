//! Outputs going away and coming back, in `wm_dispatch_base::output_cycle::hotplug`.
use crate::output::effects::Effects;
use crate::state::State;
use wayland_server::DisplayHandle;
use wm_core::config::Config;
#[cfg(feature = "unit-tests")]
use wm_core::config::NamedOutput;
use wm_dispatch_base::output_cycle::hotplug;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_dispatch_base::output_cycle::hotplug::Connected;
pub(crate) use wm_dispatch_base::output_cycle::hotplug::HotplugState;

#[cfg(feature = "unit-tests")]
pub fn monitors_connected(wm: &mut State, monitors: &[Connected]) {
    hotplug::monitors_connected::<Effects>(wm, monitors);
}

pub fn start_outputs(
    state: &mut State,
    display: &DisplayHandle,
    refresh_mhz: i32,
    count: usize,
    config: &Config,
    backend: &str,
) {
    hotplug::start_outputs::<Effects>(state, display, refresh_mhz, count, config, backend);
}

/// Applies only the `enabled` settings of `named`; returns whether the outputs changed.
#[cfg(feature = "unit-tests")]
pub fn apply_output_states(wm: &mut State, named: &[NamedOutput]) -> bool {
    wm_dispatch_base::output_cycle::relayout::change_outputs::<Effects>(wm, |state| {
        hotplug::switch_outputs::<Effects>(state, named)
    })
}
