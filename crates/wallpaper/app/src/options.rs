//! Command line parsing and per-output settings resolution.

use shared_image::Mode;
use std::{ffi::OsString, path::PathBuf};

/// Usage line printed for `--help` and after a parse error.
pub const USAGE: &str = "wallpaper [-o NAME|*] [-i FILE|DIR] \
    [-m fill|fit|stretch|center|tile|solid] [-c #rrggbb] [--interval 30s|10m|1h] \
    [--order random|sorted] [--transition none|fade|slide|wipe] [--duration 600ms]";

/// Output name that matches every output.
const ALL_OUTPUTS: &str = "*";

/// Default background color, as 0xRRGGBB.
const DEFAULT_COLOR: u32 = 0x001e_1e2e;

/// Default transition length in nanoseconds.
const DEFAULT_DURATION_NS: u64 = 600_000_000;

/// Length of a `#rrggbb` color argument.
const COLOR_ARGUMENT_LEN: usize = 7;

/// Duration suffixes and their size in nanoseconds.
const DURATION_UNITS: [(&str, u64); 4] = [
    ("ms", 1_000_000),
    ("s", 1_000_000_000),
    ("m", 60_000_000_000),
    ("h", 3_600_000_000_000),
];

/// Transition between two images.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    None,
    Fade,
    Slide,
    Wipe,
}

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
    fn defaults() -> Self {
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
            Change::Path(path) => self.path = Some(path.clone()),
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
    Path(PathBuf),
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

/// Parsed command line: changes in order, each tagged with its target output.
pub struct Options(Vec<(String, Change)>);

/// Parse a duration such as `600ms`, `30s`, `10m` or `1h` into nanoseconds.
fn duration(text: &str) -> Result<u64, String> {
    for (suffix, nanoseconds) in DURATION_UNITS {
        let Some(digits) = text.strip_suffix(suffix) else {
            continue;
        };

        return digits
            .parse::<u64>()
            .ok()
            .and_then(|count| count.checked_mul(nanoseconds))
            .ok_or_else(|| format!("invalid duration {text}"));
    }

    Err(format!("duration needs ms, s, m or h: {text}"))
}

fn parse_color(flag: &str, text: &str) -> Result<u32, String> {
    if text.len() != COLOR_ARGUMENT_LEN || !text.starts_with('#') {
        return Err(format!("invalid option or value: {flag} {text}"));
    }

    u32::from_str_radix(&text[1..], 16).map_err(|_| "invalid RGB color".into())
}

fn parse_mode(text: &str) -> Result<Mode, String> {
    match text {
        "fill" => Ok(Mode::Fill),
        "fit" => Ok(Mode::Fit),
        "stretch" => Ok(Mode::Stretch),
        "center" => Ok(Mode::Center),
        "tile" => Ok(Mode::Tile),
        "solid" | "solid_color" => Ok(Mode::Solid),
        _ => Err(format!("unknown mode {text}")),
    }
}

fn parse_interval(text: &str) -> Result<u64, String> {
    let interval = duration(text)?;

    if interval == 0 {
        return Err("interval must be positive".into());
    }

    Ok(interval)
}

/// Parse an `--order` value into the sorted flag.
fn parse_order(text: &str) -> Result<bool, String> {
    match text {
        "sorted" => Ok(true),
        "random" => Ok(false),
        _ => Err(format!("unknown order {text}")),
    }
}

fn parse_effect(text: &str) -> Result<Effect, String> {
    match text {
        "none" => Ok(Effect::None),
        "fade" => Ok(Effect::Fade),
        "slide" => Ok(Effect::Slide),
        "wipe" => Ok(Effect::Wipe),
        _ => Err(format!("unknown transition {text}")),
    }
}

/// Parse one option and its value.
fn parse_option(flag: &str, value: OsString) -> Result<Parsed, String> {
    if matches!(flag, "-i" | "--image") {
        return Ok(Parsed::Change(Change::Path(value.into())));
    }

    let text = value.to_str().ok_or("invalid option value")?;

    let change = match flag {
        "-o" | "--output" => return Ok(Parsed::Output(text.into())),
        "-c" | "--color" => Change::Color(parse_color(flag, text)?),
        "-m" | "--mode" => Change::Mode(parse_mode(text)?),
        "--interval" => Change::Interval(parse_interval(text)?),
        "--duration" => Change::Duration(duration(text)?),
        "--order" => Change::Sorted(parse_order(text)?),
        "--transition" => Change::Effect(parse_effect(text)?),
        _ => return Err(format!("invalid option or value: {flag} {text}")),
    };

    Ok(Parsed::Change(change))
}

impl Options {
    pub fn parse() -> Result<Self, String> {
        let mut args = std::env::args_os().skip(1);
        let mut output = ALL_OUTPUTS.to_string();
        let mut changes = Vec::new();

        while let Some(option) = args.next() {
            let flag = option.to_str().ok_or("invalid option")?;

            if flag == "--help" || flag == "-h" {
                println!("{USAGE}");
                std::process::exit(0);
            }

            let value = args
                .next()
                .ok_or_else(|| format!("missing value for {flag}"))?;

            match parse_option(flag, value)? {
                Parsed::Output(name) => output = name,
                Parsed::Change(change) => changes.push((output.clone(), change)),
            }
        }

        Ok(Self(changes))
    }

    /// Settings for one output: defaults, then every change aimed at it in order.
    pub fn settings(&self, output_name: &str) -> Settings {
        let mut settings = Settings::defaults();
        let targeted = self
            .0
            .iter()
            .filter(|(target, _)| target == ALL_OUTPUTS || target == output_name);

        for (_, change) in targeted {
            settings.apply(change);
        }

        settings
    }
}
