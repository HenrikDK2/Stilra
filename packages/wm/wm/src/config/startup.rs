//! Applying the initial compositor configuration.

use super::{Config, State, io};
use crate::input::layouts::PreparedLayouts;

pub(crate) struct Companions {
    pub wallpaper: Option<Vec<String>>,
    pub wallpaper_off: bool,
    pub panel: Option<bool>,
}

impl State {
    pub(crate) fn apply_startup_config(
        &mut self,
        config: Config,
        keyboard: Option<PreparedLayouts>,
    ) -> io::Result<Companions> {
        self.set_output_scales(
            config.scale_120,
            &config.named_outputs,
            config.xwayland_scale,
            true,
        );
        self.apply_policies(config.disable_tearing, config.click_to_focus, config.idle);
        self.programs
            .configure_spawns(&config.keys.commands, &config.keyboard_layouts);
        self.programs.configure_bell(config.bell.as_deref());
        self.configure_bell_flash(config.bell_flash.unwrap_or_default());
        self.keys = config.keys;
        self.host.capture.host_key = config.nested_host_key;
        self.apply_window_settings(config.window, config.outline, config.animations);
        self.apply_apps(config.apps, config.screenshare);
        self.configure_input(
            config.input,
            config.workspace_swipe.unwrap_or(true),
            config.swipe_actions,
        );
        self.configure_keyboard_layouts(keyboard)?;

        Ok(Companions {
            wallpaper: config.wallpaper,
            wallpaper_off: config.wallpaper_off,
            panel: config.panel,
        })
    }
}
