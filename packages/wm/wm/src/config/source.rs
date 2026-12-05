//! Resolve, install, validate and read configuration from disk.

use crate::input::layouts::PreparedLayouts;
use std::{
    io,
    path::{Path, PathBuf},
};

use wm_core::config::{Config, DEFAULT_CONFIG};

/// The `--config` path, else `$XDG_CONFIG_HOME/stilra/config` (`~/.config/stilra/config`).
pub fn path(explicit: Option<PathBuf>, install: bool) -> io::Result<Option<PathBuf>> {
    if let Some(path) = explicit {
        if let Err(error) = path.metadata()
            && error.kind() == io::ErrorKind::NotFound
        {
            return Err(io::Error::new(
                error.kind(),
                format!("{}: {error}", path.display()),
            ));
        }

        return Ok(Some(path));
    }

    let path = stilra_config::default_path();

    if install
        && let Some(path) = &path
        && let Err(error) = stilra_config::create_default(path, DEFAULT_CONFIG)
    {
        stilra_log::warn!("config", "wm: could not create {}: {error}", path.display());
        return Ok(None);
    }

    Ok(path)
}

pub(crate) struct Loaded {
    pub config: Config,
    pub keyboard: Option<PreparedLayouts>,
}

fn with_fallback(loaded: Result<Loaded, Vec<String>>, modifier: u32) -> (Loaded, Vec<String>) {
    match loaded {
        Ok(config) => (config, Vec::new()),
        Err(errors) => (
            Loaded {
                config: Config::parse(DEFAULT_CONFIG, modifier).expect("embedded configuration"),
                keyboard: None,
            },
            errors,
        ),
    }
}

pub fn read_config(
    path: Option<&Path>,
    modifier: u32,
    required: bool,
) -> Result<Loaded, Vec<String>> {
    let parse = |source: &str| Config::parse(source, modifier);

    let parsed = if let Some(path) = path {
        match std::fs::read(path) {
            Ok(bytes) => stilra_config::parse_utf8(&bytes, parse),
            Err(error) if !required && error.kind() == io::ErrorKind::NotFound => {
                parse(DEFAULT_CONFIG)
            }
            Err(error) => return Err(vec![format!("{}: {error}", path.display())]),
        }
    } else {
        parse(DEFAULT_CONFIG)
    };
    let config = parsed.map_err(|errors| {
        let file = path.unwrap_or(Path::new("config")).to_string_lossy();
        errors.iter().map(|d| d.format(&file)).collect::<Vec<_>>()
    })?;
    let keyboard = PreparedLayouts::load(&config, path).map_err(|error| {
        let file = path.unwrap_or(Path::new("config")).display();

        vec![format!("{file}: {error}")]
    })?;

    Ok(Loaded { config, keyboard })
}

/// Loads startup settings or validates them and exits before opening a display.
pub fn load_startup(
    path: Option<&Path>,
    modifier: u32,
    required: bool,
    check: bool,
) -> Option<(Loaded, Vec<String>)> {
    let loaded = read_config(path, modifier, required);

    if let Err(errors) = &loaded {
        stilra_log::warn!("config", "{}", errors.join("\n"));

        if check {
            stilra_log::flush();
            std::process::exit(1);
        }
    }

    (!check).then(|| with_fallback(loaded, modifier))
}
