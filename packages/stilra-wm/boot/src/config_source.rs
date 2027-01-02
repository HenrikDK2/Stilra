//! Resolves, installs, validates and reads configuration from disk.

use std::{
    io,
    os::fd::AsFd,
    path::{Path, PathBuf},
};
use wm_input::layouts::PreparedLayouts;

use stilra_config::WatchedConfig;
use stilra_sys::event::Poll;
use stilra_sys_dmabuf::pool::Background;
use wm_settings::config::{Config, DEFAULT_CONFIG, Diagnostic};

pub const RELOAD_TOKEN: u64 = 18;

type Snapshot = Result<Loaded, Vec<String>>;
type ReloadResult = (PathBuf, Snapshot);

/// Read and compile configs off the event loop, keeping at most one pending save.
pub struct Reload {
    watch: WatchedConfig,
    worker: Background<ReloadResult>,
    finished: Vec<ReloadResult>,
    running: bool,
    pending: Option<PathBuf>,
}

impl Reload {
    pub fn for_watch(watch: Option<WatchedConfig>, poll: &Poll) -> io::Result<Option<Self>> {
        let Some(watch) = watch else {
            return Ok(None);
        };

        let worker = Background::new("config")?;
        poll.watch(worker.as_fd(), RELOAD_TOKEN)?;

        Ok(Some(Self {
            watch,
            worker,
            finished: Vec::new(),
            running: false,
            pending: None,
        }))
    }

    pub fn saved(&mut self, modifier: wm_core_api::keymap::Mods) -> io::Result<()> {
        if let Some(path) = self.watch.on_ready(Path::to_path_buf)? {
            if self.running {
                self.pending = Some(path);
            } else {
                self.submit(path, modifier);
            }
        }

        Ok(())
    }

    pub fn ready(&mut self, modifier: wm_core_api::keymap::Mods) -> Option<ReloadResult> {
        self.worker.finished(&mut self.finished);
        let result = self.finished.pop()?;
        self.running = false;

        if let Some(path) = self.pending.take() {
            self.submit(path, modifier);
            return None;
        }

        Some(result)
    }

    fn submit(&mut self, path: PathBuf, modifier: wm_core_api::keymap::Mods) {
        self.running = true;
        self.worker.spawn(move || {
            let result = read_config(Some(&path), modifier, true);

            (path, result)
        });
    }
}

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

pub struct Loaded {
    pub config: Config,
    pub keyboard: Option<PreparedLayouts>,
    /// Settings that contradict each other; the rest of the file applies.
    pub warnings: Vec<String>,
}

fn with_fallback(
    loaded: Result<Loaded, Vec<String>>,
    modifier: wm_core_api::keymap::Mods,
) -> (Loaded, Vec<String>) {
    match loaded {
        Ok(mut loaded) => {
            let warnings = std::mem::take(&mut loaded.warnings);
            (loaded, warnings)
        }
        Err(errors) => (defaults(modifier), errors),
    }
}

pub fn defaults(modifier: wm_core_api::keymap::Mods) -> Loaded {
    let mut config = Config::parse(DEFAULT_CONFIG, modifier).expect("embedded configuration");
    let keyboard = PreparedLayouts::load(&mut config, None).unwrap_or_else(|_| {
        config.keyboard_layouts.clear();
        None
    });

    Loaded {
        config,
        keyboard,
        warnings: Vec::new(),
    }
}

pub fn read_config(
    path: Option<&Path>,
    modifier: wm_core_api::keymap::Mods,
    required: bool,
) -> Result<Loaded, Vec<String>> {
    let parse = |source: &str| Config::parse(source, modifier);

    let parsed = if let Some(path) = path {
        match stilra_config::read_bytes(path) {
            Ok(bytes) => stilra_config::parse_utf8(&bytes, parse),
            Err(error) if !required && error.kind() == io::ErrorKind::NotFound => {
                parse(DEFAULT_CONFIG)
            }
            Err(error) => return Err(vec![format!("{}: {error}", path.display())]),
        }
    } else {
        parse(DEFAULT_CONFIG)
    };
    let file = path.unwrap_or(Path::new("config")).to_string_lossy();
    let format = |problems: &[Diagnostic]| problems.iter().map(|d| d.format(&file)).collect();
    let mut config = parsed.map_err(|errors| -> Vec<String> { format(&errors) })?;
    let keyboard = PreparedLayouts::load(&mut config, path)
        .map_err(|error| vec![format!("{file}: {error}")])?;

    let warnings: Vec<String> = format(&config.warnings);

    if !warnings.is_empty() {
        stilra_log::warn!("config", "{}", warnings.join("\n"));
    }

    Ok(Loaded {
        config,
        keyboard,
        warnings,
    })
}

/// Loads startup settings, falling back to the defaults when they do not read.
pub fn load_startup(
    path: Option<&Path>,
    modifier: wm_core_api::keymap::Mods,
    required: bool,
) -> (Loaded, Vec<String>) {
    let loaded = read_config(path, modifier, required);

    if let Err(errors) = &loaded {
        stilra_log::warn!("config", "{}", errors.join("\n"));
    }

    with_fallback(loaded, modifier)
}

/// `stilra config check [PATH]`: the warnings, or else the errors, of the settings at `PATH`
/// or in the default file.
pub fn check(path: Option<PathBuf>) -> Result<Vec<String>, Vec<String>> {
    let required = path.is_some();
    let path = self::path(path, false).map_err(|error| vec![error.to_string()])?;

    read_config(path.as_deref(), wm_core_api::keymap::Mods::SUPER, required)
        .map(|loaded| loaded.warnings)
}
