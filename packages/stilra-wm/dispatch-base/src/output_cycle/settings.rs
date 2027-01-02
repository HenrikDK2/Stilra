//! The `output` blocks of the config applied to the connected and absent outputs.
use super::{OutputEffects, hotplug::switch_outputs, relayout::change_outputs};
use super::{scale::set_output_scales, size::sync_output_monitors};
use crate::State;
use wm_settings::config::{Config, NamedOutput};

/// Applies the `output` blocks of a reloaded config.
pub fn reload_outputs<E: OutputEffects>(state: &mut State, config: &Config) {
    let changed = state.displays.monitors.configure(config);
    apply_monitor_settings::<E>(state, changed);
}

/// Changes the output `id` until the `output` blocks of the config change.
pub fn change_output<E: OutputEffects>(state: &mut State, id: u32, change: NamedOutput) {
    let away = &state.displays.unplugged;

    if let Some(output) = state.outputs.iter().chain(away).find(|o| o.id == id) {
        state.displays.monitors.change(output, change);
        apply_monitor_settings::<E>(state, true);
        (state.arranger.full)(state);
    }
}

/// Gives headless outputs the size and refresh rate they are set to.
pub fn set_headless_modes(state: &mut State) -> bool {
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
pub fn follow_monitor_settings<E: OutputEffects>(
    wm: &mut State,
    update: impl FnOnce(&mut State) -> bool,
) -> bool {
    let settings = &wm.displays.monitors;
    let (scale, xwayland) = settings.scales();
    let named = settings.named().to_vec();
    set_output_scales::<E>(wm, scale, &named, xwayland, false);

    change_outputs::<E>(wm, |state| {
        let updated = update(state);
        switch_outputs::<E>(state, &named) || updated
    })
}

fn apply_monitor_settings<E: OutputEffects>(wm: &mut State, changed: bool) {
    // KMS plans its own modes.
    let resized = follow_monitor_settings::<E>(wm, |state| {
        !state.clock.presentation && set_headless_modes(state)
    });

    // `workspaces` and `primary` can change what the same outputs show.
    if !resized && changed {
        sync_output_monitors::<E>(wm);
    }
}
