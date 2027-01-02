//! Outputs going away and coming back, in `wm_dispatch_base::output_cycle::hotplug`.
use crate::output::effects::Effects;
use crate::state::State;
use wayland_server::DisplayHandle;
use wm_core::config::Config;
use wm_dispatch_base::output_cycle::hotplug;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_dispatch_base::output_cycle::hotplug::Connected;
pub(crate) use wm_dispatch_base::output_cycle::hotplug::HotplugState;
#[cfg(feature = "unit-tests")]
use {
    crate::output::outputs::add_outputs, crate::window_management::arrange::ArrangeState as _,
    wm_core::config::NamedOutput,
};

#[cfg(feature = "unit-tests")]
pub(crate) fn monitors_connected(wm: &mut State, monitors: &[Connected]) {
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
pub(crate) fn apply_output_states(wm: &mut State, named: &[NamedOutput]) -> bool {
    wm_dispatch_base::output_cycle::relayout::change_outputs::<Effects>(wm, |state| {
        hotplug::switch_outputs::<Effects>(state, named)
    })
}

#[cfg(feature = "unit-tests")]
mod tests;

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn output_swap_switches_to_a_previously_disabled_monitor_in_one_reload() {
    let (harness, _client) = crate::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    add_outputs(&mut state, 1);
    let mut first = NamedOutput::new(&state.outputs[0].name);
    let mut second = NamedOutput::new(&state.outputs[1].name);
    second.enabled = Some(false);
    assert!(apply_output_states(
        &mut state,
        std::slice::from_ref(&second)
    ));
    assert_eq!(state.outputs[0].name, first.name);
    first.enabled = Some(false);
    assert!(apply_output_states(
        &mut state,
        std::slice::from_ref(&first)
    ));
    assert_eq!(state.outputs.len(), 1);
    assert_eq!(state.outputs[0].name, second.name);
    assert!(!apply_output_states(&mut state, &[first, second]));
    assert_eq!(state.outputs.len(), 1);
}
