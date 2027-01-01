//! The `output` blocks of the config applied to the connected and absent outputs.

#[cfg(feature = "unit-tests")]
use super::outputs::Output;
use crate::output::hotplug::switch_outputs;
use crate::output::output_scale::set_output_scales;
use crate::output::output_size::sync_output_monitors;
use crate::output::relayout::change_outputs;
use crate::state::State;
use crate::window_management::arrange::ArrangeState as _;
use wm_core::config::{Config, NamedOutput};
#[cfg(feature = "unit-tests")]
use wm_view_model::monitor_settings::MonitorSettings;

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn live_position_does_not_save_the_connectors_scale_into_the_monitor_block() {
    let config = Config::parse(
        "output DP-1 {\n scale = 1.25\n}\noutput DP-2 {\n scale = 2\n}\n\
         output \"ACM Wide 2\" {\n position = 0,0\n}\n",
        wm_core::keymap::Mods::SUPER,
    )
    .unwrap();
    let mut settings = MonitorSettings::default();
    settings.configure(&config);

    let mut output = Output::new(2, 1280, 720);
    output.name = "DP-1".into();
    output.description = "ACM Wide 2".into();
    assert_eq!(settings.of(&output).unwrap().scale_120, Some(150));

    let mut change = NamedOutput::new("");
    change.position = Some((500, 300));
    settings.change(&output, change);
    output.name = "DP-2".into();
    let moved = settings.of(&output).unwrap();
    assert_eq!(moved.scale_120, Some(240));
    assert_eq!(moved.position, Some((500, 300)));
}

/// Applies the `output` blocks of a reloaded config.
pub(crate) fn reload_outputs(state: &mut State, config: &Config) {
    let changed = state.displays.monitors.configure(config);
    apply_monitor_settings(state, changed);
}

/// Changes the output `id` until the `output` blocks of the config change.
pub(crate) fn change_output(state: &mut State, id: u32, change: NamedOutput) {
    let away = &state.displays.unplugged;

    if let Some(output) = state.outputs.iter().chain(away).find(|o| o.id == id) {
        state.displays.monitors.change(output, change);
        apply_monitor_settings(state, true);
        state.arrange();
    }
}

/// Gives headless outputs the size and refresh rate they are set to.
pub(super) fn set_headless_modes(state: &mut State) -> bool {
    let mut changed = false;

    for output in state
        .outputs
        .iter_mut()
        .chain(&mut state.displays.unplugged)
    {
        let Some(mode) = state.displays.monitors.of(output).and_then(|o| o.mode) else {
            continue;
        };
        let size = (mode.width, mode.height);
        let refresh_mhz = mode.refresh_mhz.unwrap_or(output.refresh_mhz);

        if (output.native_size(), output.refresh_mhz) != (size, refresh_mhz) {
            output.set_native_size(size);
            output.refresh_mhz = refresh_mhz;
            changed = true;
        }
    }

    changed
}

/// Runs `update`, which tells whether it changed an output, with the settings of every
/// monitor applied to the outputs that stay, go and come. Returns whether any did.
pub(super) fn follow_monitor_settings(
    wm: &mut State,
    update: impl FnOnce(&mut State) -> bool,
) -> bool {
    let settings = &wm.displays.monitors;
    let (scale, xwayland) = settings.scales();
    let named = settings.named().to_vec();
    set_output_scales(wm, scale, &named, xwayland, false);

    change_outputs(wm, |state| {
        let updated = update(state);
        switch_outputs(state, &named) || updated
    })
}

fn apply_monitor_settings(wm: &mut State, changed: bool) {
    // KMS plans its own modes.
    let resized = follow_monitor_settings(wm, |state| {
        !state.clock.presentation && set_headless_modes(state)
    });

    // `workspaces` and `primary` can change what the same outputs show.
    if !resized && changed {
        sync_output_monitors(wm);
    }
}
