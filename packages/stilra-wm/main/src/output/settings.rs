//! The `output` blocks of the config applied to the connected and absent outputs.

#[cfg(feature = "unit-tests")]
use super::outputs::Output;
use crate::output::relayout::OutputRelayoutState;
use crate::{prelude::*, state::State};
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

/// Output settings behaviour of the compositor.
pub(crate) trait OutputSettingsState: Sized {
    /// Applies the `output` blocks of a reloaded config.
    fn reload_outputs(&mut self, config: &Config);
    /// Changes the output `id` until the `output` blocks of the config change.
    fn change_output(&mut self, id: u32, change: NamedOutput);
    /// Gives headless outputs the size and refresh rate they are set to.
    fn set_headless_modes(&mut self) -> bool;
    /// Runs `update`, which tells whether it changed an output, with the settings of every
    /// monitor applied to the outputs that stay, go and come. Returns whether any did.
    fn follow_monitor_settings(&mut self, update: impl FnOnce(&mut Self) -> bool) -> bool;
    fn apply_monitor_settings(&mut self, changed: bool);
}

impl OutputSettingsState for State {
    fn reload_outputs(&mut self, config: &Config) {
        let changed = self.displays.monitors.configure(config);
        self.apply_monitor_settings(changed);
    }

    fn change_output(&mut self, id: u32, change: NamedOutput) {
        let away = &self.displays.unplugged;

        if let Some(output) = self.outputs.iter().chain(away).find(|o| o.id == id) {
            self.displays.monitors.change(output, change);
            self.apply_monitor_settings(true);
            self.arrange();
        }
    }

    fn set_headless_modes(&mut self) -> bool {
        let mut changed = false;

        for output in self.outputs.iter_mut().chain(&mut self.displays.unplugged) {
            let Some(mode) = self.displays.monitors.of(output).and_then(|o| o.mode) else {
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

    fn follow_monitor_settings(&mut self, update: impl FnOnce(&mut Self) -> bool) -> bool {
        let settings = &self.displays.monitors;
        let (scale, xwayland) = settings.scales();
        let named = settings.named().to_vec();
        self.set_output_scales(scale, &named, xwayland, false);

        self.change_outputs(|state| {
            let updated = update(state);
            state.switch_outputs(&named) || updated
        })
    }

    fn apply_monitor_settings(&mut self, changed: bool) {
        // KMS plans its own modes.
        let resized = self.follow_monitor_settings(|state| {
            !state.clock.presentation && state.set_headless_modes()
        });

        // `workspaces` and `primary` can change what the same outputs show.
        if !resized && changed {
            self.sync_output_monitors();
        }
    }
}
