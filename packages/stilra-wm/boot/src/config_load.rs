//! The configuration the compositor starts with; `wm/main` applies it.

use crate::{args::Options, config_source as source};
use std::path::PathBuf;
use stilra_config::WatchedConfig;
use wm_input::layouts::PreparedLayouts;
use wm_settings::config::Config;

const GREETER_CONFIG: &str = "workspace-swipe = no
idle {
    dim = off
    lock = off
    screen-off = off
    suspend = off
}
";

pub struct Startup {
    pub path: Option<PathBuf>,
    pub watch: Option<WatchedConfig>,
    pub loaded: source::Loaded,
    pub errors: Vec<String>,
}

pub fn load(options: &mut Options) -> Result<Option<Startup>, Box<dyn std::error::Error>> {
    #[cfg(debug_assertions)]
    if options.backend == "headless" {
        wm_ops_base::diagnostics::log::test_logging();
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
