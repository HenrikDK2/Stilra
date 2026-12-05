//! Resolve, install, validate and read configuration from disk.

use crate::input::layouts::PreparedLayouts;
use std::{
    io,
    path::{Path, PathBuf},
};

use wm_core::config::{Config, DEFAULT_CONFIG, Diagnostic};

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
        eprintln!("wm: could not create {}: {error}", path.display());
        return Ok(None);
    }

    Ok(path)
}

pub fn watch(path: Option<&Path>, enabled: bool) -> io::Result<Option<stilra_sys::inotify::Watch>> {
    path.filter(|_| enabled)
        .map(stilra_sys::inotify::Watch::new)
        .transpose()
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
    let source = if let Some(path) = path {
        match std::fs::read(path) {
            Ok(bytes) => match String::from_utf8(bytes) {
                Ok(source) => source,
                Err(err) => {
                    let bytes = err.as_bytes();
                    let lossy = String::from_utf8_lossy(bytes);
                    let mut errors = Config::parse(&lossy, modifier).err().unwrap_or_default();

                    for (i, line) in bytes.split(|&v| v == b'\n').enumerate() {
                        let mut column = 1;

                        for chunk in line.utf8_chunks() {
                            column += chunk.valid().chars().count();

                            if !chunk.invalid().is_empty() {
                                errors.push(Diagnostic::encoding(
                                    i + 1,
                                    column,
                                    &String::from_utf8_lossy(line),
                                ));
                                column += 1;
                            }
                        }
                    }

                    errors.sort_by_key(|d| (d.line, d.column));
                    return Err(errors
                        .iter()
                        .map(|d| d.format(&path.to_string_lossy()))
                        .collect());
                }
            },
            Err(e) if !required && e.kind() == io::ErrorKind::NotFound => DEFAULT_CONFIG.into(),
            Err(e) => return Err(vec![format!("{}: {e}", path.display())]),
        }
    } else {
        DEFAULT_CONFIG.into()
    };
    let config = Config::parse(&source, modifier).map_err(|errors| {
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
        eprintln!("{}", errors.join("\n"));

        if check {
            std::process::exit(1);
        }
    }

    (!check).then(|| with_fallback(loaded, modifier))
}
