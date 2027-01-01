//! Applying the initial compositor configuration.

use super::{Config, State, io, source};
use crate::config::ConfigState as _;
use crate::config::companions::ConfigCompanionsState as _;
use crate::input::input_devices::apply::DeviceApplyState as _;
use crate::input::layouts::LayoutState as _;
use crate::{
    args::Options, capture::indicator::colors::ShareIndicator as _,
    handlers::session::system_bell::configure_bell_flash, input::layouts::PreparedLayouts,
};
use std::path::{Path, PathBuf};
use stilra_config::WatchedConfig;

const GREETER_CONFIG: &str = "workspace-swipe = no
idle {
    dim = off
    lock = off
    screen-off = off
    suspend = off
}
";

pub(crate) struct Startup {
    pub path: Option<PathBuf>,
    pub watch: Option<WatchedConfig>,
    pub loaded: source::Loaded,
    pub errors: Vec<String>,
}

pub(crate) fn load(options: &mut Options) -> Result<Option<Startup>, Box<dyn std::error::Error>> {
    #[cfg(debug_assertions)]
    if options.backend == "headless" {
        crate::diagnostics::test_logging();
    }

    stilra_log::info!(
        "startup",
        backend = options.backend,
        renderer = options.renderer,
        "compositor configuration"
    );

    if options.greeter.is_some() {
        let mut config = Config::parse(GREETER_CONFIG, options.modifier)
            .expect("embedded greeter configuration");
        config.theme = stilra_config::theme::for_greeter();

        if options.backend == "headless"
            && let Some(scale) = stilra_sys::test_string!("WM_TEST_GREETER_SCALE_120")
            && let Ok(scale) = scale.parse::<u32>()
            && (60..=480).contains(&scale)
        {
            config.scale_120 = Some(scale);
        }

        // Passwords are typed on the system's layout. Without a usable one, US keys still log in.
        let keyboard = PreparedLayouts::load(&mut config, None)
            .unwrap_or_else(|error| {
                stilra_log::warn!(
                    "startup",
                    error = error,
                    "login keyboard layout unavailable"
                );
                None
            })
            .and_then(PreparedLayouts::into_login);

        return Ok(Some(Startup {
            path: None,
            watch: None,
            loaded: source::Loaded {
                config,
                keyboard,
                warnings: Vec::new(),
            },
            errors: Vec::new(),
        }));
    }

    let required = options.config.is_some();
    let watch_enabled = !options.kms_options.dry;
    let path = source::path(options.config.take(), watch_enabled)?;
    stilra_log::info!("config", path = path, "compositor configuration source");
    let watch = path
        .as_deref()
        .filter(|_| watch_enabled)
        .map(WatchedConfig::open)
        .transpose()?;

    let (loaded, errors) = source::load_startup(path.as_deref(), options.modifier, required);

    Ok(Some(Startup {
        path,
        watch,
        loaded,
        errors,
    }))
}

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

pub(crate) trait StartupState {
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
