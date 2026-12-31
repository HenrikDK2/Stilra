//! Command line parsing and per-output settings resolution.

use std::{ffi::OsString, path::PathBuf};
use stilra_config::{Alpha, Color, DurationError, Units, monitor_block_settings, parse_nanos};
use stilra_image::Mode;

/// Usage line printed for `--help` and after a parse error.
pub const USAGE: &str = "stilra-wallpaper [-o NAME|*] [-i FILE|DIR] \
    [-m fill|fit|stretch|center|tile|solid] [-c #rrggbb] [--interval 30s|10m|1h] \
    [--order random|sorted] [--transition none|fade|slide|wipe] [--duration 600ms] \
    [--reset path|mode|color|interval|order|transition|duration]";

/// Output name that matches every output.
const ALL_OUTPUTS: &str = "*";
const DEFAULT: &str = include_str!("default.conf");

use stilra_image::published::DEFAULT_COLOR;

/// Default transition length in nanoseconds.
const DEFAULT_DURATION_NS: u64 = 600_000_000;

use stilra_image::transition::Effect;

/// Fully resolved settings for one output.
#[derive(Clone)]
pub struct Settings {
    /// Image file or directory to draw from.
    pub path: Option<PathBuf>,
    pub mode: Mode,
    /// Background color as 0xRRGGBB.
    pub color: u32,
    /// Nanoseconds between images; zero disables rotation.
    pub interval: u64,
    /// Play files in name order instead of random order.
    pub sorted: bool,
    pub effect: Effect,
    /// Transition length in nanoseconds.
    pub duration: u64,
}

impl Settings {
    pub fn defaults() -> Self {
        Self {
            path: None,
            mode: Mode::Fill,
            color: DEFAULT_COLOR,
            interval: 0,
            sorted: false,
            effect: Effect::Fade,
            duration: DEFAULT_DURATION_NS,
        }
    }

    fn apply(&mut self, change: &Change) {
        match change {
            Change::Path(path) => self.path.clone_from(path),
            Change::Mode(mode) => self.mode = *mode,
            Change::Color(color) => self.color = *color,
            Change::Interval(interval) => self.interval = *interval,
            Change::Sorted(sorted) => self.sorted = *sorted,
            Change::Effect(effect) => self.effect = *effect,
            Change::Duration(duration) => self.duration = *duration,
        }
    }
}

/// One setting changed by one option.
#[derive(Clone)]
enum Change {
    Path(Option<PathBuf>),
    Mode(Mode),
    Color(u32),
    Interval(u64),
    Sorted(bool),
    Effect(Effect),
    Duration(u64),
}

/// Result of parsing one option: a change or a switch of target output.
enum Parsed {
    Change(Change),
    Output(String),
}

/// Changes in order, each tagged with its target: every output, or one named by connector
/// or by make, model and serial.
pub struct Options(Vec<(String, Change)>);

/// Failure while parsing wallpaper CLI flags or configuration settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OptionsError {
    InvalidOption,
    InvalidOptionValue,
    MissingValue(String),
    InvalidFlagValue { flag: String, value: String },
    UnknownMode(String),
    UnknownOrder(String),
    UnknownTransition(String),
    InvalidSetting,
    UnknownSetting(String),
    MissingDurationUnit(String),
    InvalidDuration(String),
    NonPositiveInterval,
}

impl std::fmt::Display for OptionsError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidOption => out.write_str("invalid option"),
            Self::InvalidOptionValue => out.write_str("invalid option value"),
            Self::MissingValue(flag) => write!(out, "missing value for {flag}"),
            Self::InvalidFlagValue { flag, value } => {
                write!(out, "invalid option or value: {flag} {value}")
            }
            Self::UnknownMode(value) => write!(out, "unknown mode {value}"),
            Self::UnknownOrder(value) => write!(out, "unknown order {value}"),
            Self::UnknownTransition(value) => write!(out, "unknown transition {value}"),
            Self::InvalidSetting => out.write_str("invalid wallpaper setting"),
            Self::UnknownSetting(key) => write!(out, "unknown wallpaper setting {key}"),
            Self::MissingDurationUnit(value) => {
                write!(out, "duration needs ms, s, m or h: {value}")
            }
            Self::InvalidDuration(value) => write!(out, "invalid duration {value}"),
            Self::NonPositiveInterval => out.write_str("interval must be positive"),
        }
    }
}

impl std::error::Error for OptionsError {}

/// Parse a duration such as `600ms`, `30s`, `10m` or `1h` into nanoseconds.
fn duration(text: &str) -> Result<u64, OptionsError> {
    parse_nanos(text, Units::LONG).map_err(|error| match error {
        DurationError::MissingUnit => OptionsError::MissingDurationUnit(text.to_owned()),
        DurationError::Invalid => OptionsError::InvalidDuration(text.to_owned()),
    })
}

fn parse_color(flag: &str, text: &str) -> Result<u32, OptionsError> {
    Color::parse(text, Alpha::Never)
        .map(Color::rgb)
        .ok_or_else(|| OptionsError::InvalidFlagValue {
            flag: flag.to_owned(),
            value: text.to_owned(),
        })
}

fn parse_interval(text: &str) -> Result<u64, OptionsError> {
    let interval = duration(text)?;

    if interval == 0 {
        return Err(OptionsError::NonPositiveInterval);
    }

    Ok(interval)
}

/// Parse an `--order` value into the sorted flag.
fn parse_order(text: &str) -> Result<bool, OptionsError> {
    match text {
        "sorted" => Ok(true),
        "random" => Ok(false),
        _ => Err(OptionsError::UnknownOrder(text.to_owned())),
    }
}

fn parse_effect(text: &str) -> Result<Effect, OptionsError> {
    match text {
        "none" => Ok(Effect::None),
        "fade" => Ok(Effect::Fade),
        "slide" => Ok(Effect::Slide),
        "wipe" => Ok(Effect::Wipe),
        _ => Err(OptionsError::UnknownTransition(text.to_owned())),
    }
}

/// Parse one option and its value.
fn parse_option(flag: &str, value: OsString) -> Result<Parsed, OptionsError> {
    if matches!(flag, "-i" | "--image") {
        return Ok(Parsed::Change(Change::Path(Some(value.into()))));
    }

    let text = value.to_str().ok_or(OptionsError::InvalidOptionValue)?;

    let change = match flag {
        "-o" | "--output" => return Ok(Parsed::Output(text.into())),
        "-c" | "--color" => Change::Color(parse_color(flag, text)?),
        "-m" | "--mode" => Change::Mode(
            Mode::parse(text).ok_or_else(|| OptionsError::UnknownMode(text.to_owned()))?,
        ),
        "--interval" => Change::Interval(parse_interval(text)?),
        "--duration" => Change::Duration(duration(text)?),
        "--order" => Change::Sorted(parse_order(text)?),
        "--transition" => Change::Effect(parse_effect(text)?),
        _ => {
            return Err(OptionsError::InvalidFlagValue {
                flag: flag.to_owned(),
                value: text.to_owned(),
            });
        }
    };

    Ok(Parsed::Change(change))
}

// An explicit reset must override earlier layers, even for an absent image or
// a disabled slideshow (neither has a command-line value).
fn reset(key: &str) -> Result<Change, OptionsError> {
    let defaults = Settings::defaults();
    Ok(match key {
        "path" => Change::Path(defaults.path),
        "mode" => Change::Mode(defaults.mode),
        "color" => Change::Color(defaults.color),
        "interval" => Change::Interval(defaults.interval),
        "order" => Change::Sorted(defaults.sorted),
        "transition" => Change::Effect(defaults.effect),
        "duration" => Change::Duration(defaults.duration),
        _ => return Err(OptionsError::UnknownSetting(key.to_owned())),
    })
}

fn config_changes(source: &str) -> Result<Vec<(String, Change)>, OptionsError> {
    let mut changes = Vec::new();
    let home = std::env::var_os("HOME");

    for (monitor, key, value) in monitor_block_settings(source, "wallpaper") {
        let target = monitor.unwrap_or(ALL_OUTPUTS);
        if value == "@default" {
            changes.push((target.to_owned(), reset(key)?));
            continue;
        }

        let (flag, value) = match key {
            "path" => {
                let path = home
                    .as_ref()
                    .and_then(|home| {
                        if value == "~" {
                            Some(PathBuf::from(home))
                        } else {
                            value
                                .strip_prefix("~/")
                                .map(|relative| PathBuf::from(home).join(relative))
                        }
                    })
                    .unwrap_or_else(|| PathBuf::from(value));
                ("--image".to_owned(), path.into_os_string())
            }
            _ => (format!("--{key}"), OsString::from(value)),
        };

        if let Parsed::Change(change) = parse_option(&flag, value)? {
            changes.push((target.to_owned(), change));
        }
    }

    // A block for one monitor overrides the shared one, wherever they stand.
    // perf-ok: stable order matters (settings of one target keep file order)
    changes.sort_by_key(|(target, _)| target != ALL_OUTPUTS);

    Ok(changes)
}

impl Options {
    fn command_line(
        mut args: impl Iterator<Item = OsString>,
    ) -> Result<(Option<PathBuf>, Self), OptionsError> {
        let mut output = ALL_OUTPUTS.to_string();
        let mut changes = Vec::new();
        let mut path = None;

        while let Some(option) = args.next() {
            let flag = option.to_str().ok_or(OptionsError::InvalidOption)?;

            if flag == "--help" || flag == "-h" {
                println!("{USAGE}");
                stilra_log::flush();
                std::process::exit(0);
            }

            let value = args
                .next()
                .ok_or_else(|| OptionsError::MissingValue(flag.to_owned()))?;

            if flag == "--config" {
                path = Some(PathBuf::from(value));
                continue;
            }

            // Keep --image literal, including files named "@default".
            if flag == "--reset" {
                let key = value.to_str().ok_or(OptionsError::InvalidSetting)?;
                changes.push((output.clone(), reset(key)?));
                continue;
            }

            match parse_option(flag, value)? {
                Parsed::Output(name) => output = name,
                Parsed::Change(change) => changes.push((output.clone(), change)),
            }
        }

        Ok((path, Self(changes)))
    }

    pub fn parse() -> Result<Self, OptionsError> {
        let (path, Self(changes)) = Self::command_line(std::env::args_os().skip(1))?;
        let defaults = config_changes(DEFAULT).expect("embedded wallpaper configuration");
        stilra_log::info!("config", path = path, "wallpaper configuration");
        let source = stilra_config::load_block(path.as_deref(), "wallpaper", DEFAULT);
        let from_file = source
            .map_err(|error| error.to_string())
            .and_then(|source| config_changes(&source).map_err(|error| error.to_string()));
        let mut combined = defaults;

        match from_file {
            Ok(settings) => combined.extend(settings),
            Err(error) => stilra_log::warn!("app", "wallpaper: cannot load defaults: {error}"),
        }

        combined.extend(changes);

        Ok(Self(combined))
    }

    /// Settings for one output: defaults, then every change aimed at it in order. Changes
    /// for the monitor's `description` come after those for its connector `name`.
    pub fn settings(&self, name: &str, description: &str) -> Settings {
        let mut settings = Settings::defaults();
        let for_port = |target: &str| target == ALL_OUTPUTS || target == name;
        let for_monitor = |target: &str| !for_port(target) && target == description;
        let port = self.0.iter().filter(|(target, _)| for_port(target));
        let monitor = self.0.iter().filter(|(target, _)| for_monitor(target));

        for (_, change) in port.chain(monitor) {
            settings.apply(change);
        }

        settings
    }
}

#[cfg(test)]
mod tests;
