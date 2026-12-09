//! Applying the initial compositor configuration.

use super::{Config, State, io, source};
use crate::{args::Options, backend::nested::probe::Host, input::layouts::PreparedLayouts};
use std::path::{Path, PathBuf};
use stilra_config::{Theme, WatchedConfig};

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
        config.theme = Theme::for_greeter();

        if options.backend == "headless"
            && let Ok(scale) = std::env::var("WM_TEST_GREETER_SCALE_120")
            && let Ok(scale) = scale.parse::<u32>()
            && (60..=480).contains(&scale)
        {
            config.scale_120 = Some(scale);
        }

        return Ok(Some(Startup {
            path: None,
            watch: None,
            loaded: source::Loaded {
                config,
                keyboard: None,
            },
            errors: Vec::new(),
        }));
    }

    let required = options.config.is_some();
    let watch_enabled = !options.check && !options.kms_options.dry;
    let path = source::path(options.config.take(), watch_enabled)?;
    stilra_log::info!("config", path = path, "compositor configuration source");
    let watch = path
        .as_deref()
        .filter(|_| watch_enabled)
        .map(WatchedConfig::open)
        .transpose()?;

    // Bindings parse against `Mod`, so the host decides it before the config loads.
    if options.backend == "nested" && !options.check {
        (options.modifier, options.size) =
            Host::startup(options.modifier, options.size, options.size_given)?;
    }

    let Some((loaded, errors)) =
        source::load_startup(path.as_deref(), options.modifier, required, options.check)
    else {
        return Ok(None);
    };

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

        state.notice.configure(terminal, launcher, path);
        companions.configure(state, path);
        crate::diagnostics::phase("companions-spawned");
    }

    pub(crate) fn configure(self, state: &mut State, path: Option<&Path>) {
        if !state.greeter {
            state.configure_wallpaper(self.wallpaper, self.wallpaper_off, path);
            state.configure_notifications(self.notifications, path);
            state.configure_panel(self.panel, path);
        }
    }
}

impl State {
    pub(crate) fn apply_startup_config(
        &mut self,
        config: Config,
        keyboard: Option<PreparedLayouts>,
    ) -> io::Result<()> {
        self.apply_policies(config.disable_tearing, config.click_to_focus, config.idle);
        self.profile_capture.configure(config.profile_auto_dump);
        self.profile_capture
            .set_session_max(config.profile_session_max_mib);
        self.programs
            .configure_spawns(&config.keys.commands, &config.keyboard_layouts);
        self.programs.configure_bell(config.bell.as_deref());
        self.configure_bell_flash(config.bell_flash.unwrap_or_default());
        self.keys = config.keys;
        self.host.capture.host_key = config.nested_host_key;
        self.theme = config.theme;
        self.refresh_indicator_colors();
        self.apply_window_settings(config.window, (&self.theme).into(), config.animations);
        self.apply_apps(config.apps, config.screenshare);
        self.anim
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
