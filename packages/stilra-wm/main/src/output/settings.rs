//! The `output` blocks of the config, applied in `wm_dispatch_base::output_cycle::settings`.
#[cfg(feature = "unit-tests")]
use super::outputs::Output;
use crate::output::effects::Effects;
use crate::state::State;
use wm_core::config::{Config, NamedOutput};
use wm_dispatch_base::output_cycle::settings;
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
    settings::reload_outputs::<Effects>(state, config);
}

/// Changes the output `id` until the `output` blocks of the config change.
pub(crate) fn change_output(state: &mut State, id: u32, change: NamedOutput) {
    settings::change_output::<Effects>(state, id, change);
}
