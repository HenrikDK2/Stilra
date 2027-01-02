//! Applying the initial compositor configuration.

use super::{Config, State, io};
use crate::config::ConfigState as _;
use crate::config::companions::ConfigCompanionsState as _;
use crate::input::input_devices::apply::DeviceApplyState as _;
use crate::input::layouts::LayoutState as _;
use crate::{capture::indicator::colors::ShareIndicator as _, input::layouts::PreparedLayouts};
use std::path::Path;
pub(crate) use wm_boot::config_load::{Startup, load};
use wm_proto_base::handlers::session::system_bell::configure_bell_flash;

pub(crate) struct Companions {
    pub wallpaper: Option<Vec<String>>,
    pub wallpaper_off: bool,
    pub panel: Option<bool>,
    pub notifications: Option<bool>,
}

impl Companions {
    /// Starts the companions from `config`, before the renderer opens: they load fonts and
    /// config meanwhile, and the socket queues their connections.
    pub(crate) fn start(
        config: &mut Config,
        state: &mut State,
        terminal: String,
        launcher: String,
        path: Option<&Path>,
    ) {
        let companions = Self {
            wallpaper: config.wallpaper.take(),
            wallpaper_off: config.wallpaper_off,
            panel: config.panel,
            notifications: config.notifications,
        };

        state.overlays.notice.configure(terminal, launcher, path);
        companions.configure(state, path);
        crate::diagnostics::phase("companions-spawned");
    }

    pub(crate) fn configure(self, state: &mut State, path: Option<&Path>) {
        if !state.session.greeter {
            state.configure_wallpaper(self.wallpaper, self.wallpaper_off, path);
            state.configure_notifications(self.notifications, path);
            state.configure_panel(self.panel, path);
        }
    }
}

pub trait StartupState {
    fn apply_startup_config(
        &mut self,
        config: Config,
        keyboard: Option<PreparedLayouts>,
    ) -> io::Result<()>;
}

impl StartupState for State {
    fn apply_startup_config(
        &mut self,
        config: Config,
        keyboard: Option<PreparedLayouts>,
    ) -> io::Result<()> {
        self.apply_policies(config.disable_tearing, config.click_to_focus, config.idle);
        self.diagnostics.capture.configure(config.profile_auto_dump);
        self.diagnostics
            .capture
            .set_session_max(config.profile_session_max_mib);
        self.session
            .programs
            .configure_spawns(&config.keys.commands, &config.keyboard_layouts);
        self.session.programs.configure_bell(config.bell.as_deref());
        configure_bell_flash(self, config.bell_flash.unwrap_or_default());
        self.seat.keys = config.keys;
        self.style.theme = config.theme;
        self.refresh_indicator_colors();
        self.apply_window_settings(config.window, (&self.style.theme).into(), config.animations);
        self.apply_apps(config.apps, config.screenshare);
        self.render
            .anim
            .indicator
            .machine
            .configure(config.focus_indicator);
        self.configure_input(
            config.input,
            config.workspace_swipe.unwrap_or(true),
            config.swipe_actions,
        );
        self.configure_keyboard_layouts(keyboard)
    }
}
