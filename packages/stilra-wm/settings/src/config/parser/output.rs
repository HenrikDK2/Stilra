//! Output block: HDR luminance settings and the output scale.

use super::*;
use crate::config::{HdrMetadata, SdrGamut, WorkspaceMode};

/// Reference white accepted by the output color pipeline, in nits.
const REFERENCE_WHITE_NITS: std::ops::RangeInclusive<u16> = 80..=1000;

/// Brightness percentages accepted: 10 keeps a dimmed screen readable.
const BRIGHTNESS_PERCENT: std::ops::RangeInclusive<u8> = 10..=100;

const OUTPUT_SETTINGS: &[&str] = &[
    "reference-white",
    "peak",
    "vrr",
    "min",
    "scale",
    "workspaces",
    "xwayland-scale",
    "xwayland-acceleration",
    "vividness",
    "brightness",
    "night-temperature",
    "night-from",
    "night-to",
    "night-fade",
    "latitude",
    "longitude",
    "icc",
    "sdr-gamut",
    "hdr-metadata",
    "hdr",
];

pub(super) fn is_unset(key: &str, value: &str) -> bool {
    value == "@default"
        && (super::night::KEYS.contains(&key)
            || matches!(key, "scale" | "peak" | "min" | "reference-white" | "icc"))
}

/// Output scales accepted, in 120ths (0.5 to 4).
const SCALE_120: std::ops::RangeInclusive<u32> = 60..=480;

/// Parses a decimal scale into 120ths; `None` unless it is an exact
/// multiple of 1/120 inside `SCALE_120`.
pub(super) fn scale_120(text: &str) -> Option<u32> {
    let scale = text.parse::<f64>().ok()?;

    if !scale.is_finite() {
        return None;
    }

    let units = (scale * 120.).round();

    // Accept the decimal spellings of thirds and similar (1.3333) only when
    // they land within a rounding error of a 1/120 step.
    if (units - scale * 120.).abs() > 0.01 {
        return None;
    }

    let units = units as u32;

    SCALE_120.contains(&units).then_some(units)
}

/// Validates an `output` block setting and stores its luminance in `config`.
pub(super) fn setting(key: Word, value: Word, config: &mut Config, errors: &mut Vec<Diagnostic>) {
    if is_unset(key.text, value.text) {
        return;
    }

    if key.text == "vrr" {
        match vrr(value) {
            Ok(policy) => config.vrr = policy,
            Err(problem) => errors.push(problem),
        }

        return;
    }

    if key.text == "reference-white" {
        if value.text == "auto" {
            config.color.reference_white = None;

            return;
        }

        match value.int("reference white in nits", REFERENCE_WHITE_NITS) {
            Ok(nits) => config.color.reference_white = Some(nits),
            Err(problem) => errors.push(problem),
        }

        return;
    }

    if matches!(key.text, "vividness" | "brightness") {
        let range = if key.text == "vividness" {
            0..=100
        } else {
            BRIGHTNESS_PERCENT
        };
        let number = value.text.strip_suffix('%').unwrap_or(value.text);

        match number
            .parse::<u8>()
            .ok()
            .filter(|percent| range.contains(percent))
        {
            Some(percent) if key.text == "vividness" => config.color.vividness = percent,
            Some(percent) => config.color.brightness = percent,
            None => errors.push(value.error(
                "Invalid percentage.",
                format!("{}% through {}%", range.start(), range.end()),
            )),
        }

        return;
    }

    if key.text == "sdr-gamut" {
        match value.text {
            "native" => config.color.gamut = SdrGamut::Native,
            "srgb" => config.color.gamut = SdrGamut::Srgb,
            _ => errors.push(value.error("Invalid SDR gamut.", "native or srgb")),
        }

        return;
    }

    if matches!(key.text, "hdr" | "hdr-metadata") {
        hdr_setting(key, value, config, errors);

        return;
    }

    if key.text == "icc" {
        config.color.icc = Some(super::wallpaper::expand_home(value.text));

        return;
    }

    // Night light keys are validated together when the block closes.
    if super::night::KEYS.contains(&key.text) {
        return;
    }

    if key.text == "scale" {
        match scale_120(value.text) {
            Some(scale) => config.scale_120 = Some(scale),
            None => errors.push(value.error(
                "Invalid scale.",
                "a number from 0.5 to 4 in steps of 1/120, like 1, 1.25, 1.5 or 2",
            )),
        }

        return;
    }

    if key.text == "workspaces" {
        return workspace_mode(value, config, errors);
    }

    if key.text == "xwayland-scale" {
        match value.text {
            "native" => config.xwayland_scale = XwaylandScale::Native,
            "upscale" => config.xwayland_scale = XwaylandScale::Upscale,
            _ => errors.push(value.error("Invalid xwayland-scale.", "native or upscale")),
        }

        return;
    }

    if key.text == "xwayland-acceleration" {
        return acceleration(value, config, errors);
    }

    let setting = match key.text {
        "peak" => &mut config.peak_nits,
        "min" => &mut config.min_nits,
        _ => {
            errors.push(key.unknown("an output setting", OUTPUT_SETTINGS));
            return;
        }
    };

    // Peak luminance must be positive; the minimum may be zero.
    match value.text.parse::<f64>() {
        Ok(nits) if nits.is_finite() && nits >= 0. && (key.text == "min" || nits > 0.) => {
            *setting = Some(nits);
        }
        _ => errors.push(value.error("Invalid luminance.", "nits")),
    }
}

/// `hdr` and `hdr-metadata` of the `output` block.
fn hdr_setting(key: Word, value: Word, config: &mut Config, errors: &mut Vec<Diagnostic>) {
    if key.text == "hdr" {
        match hdr_mode(value) {
            Ok(mode) => config.hdr = Some(mode),
            Err(problem) => errors.push(problem),
        }
    } else {
        match HdrMetadata::parse(value.text) {
            Some(mode) => config.color.metadata = mode,
            None => errors.push(value.error("Invalid HDR metadata.", "average, content or none")),
        }
    }
}

/// `on`, `auto` or `off`; `yes` and `no` stay valid.
pub(super) fn hdr_mode(value: Word) -> Result<crate::config::HdrMode, Diagnostic> {
    crate::config::HdrMode::parse(value.text)
        .ok_or_else(|| value.error("Invalid HDR setting.", crate::config::HdrMode::WORDS))
}

fn workspace_mode(value: Word, config: &mut Config, errors: &mut Vec<Diagnostic>) {
    let modes = [
        ("free", WorkspaceMode::Free),
        ("numbered", WorkspaceMode::Numbered),
    ];

    match value.choice("a workspace mode", &modes) {
        Ok(mode) => config.workspaces = mode,
        Err(problem) => errors.push(problem),
    }
}

fn acceleration(value: Word, config: &mut Config, errors: &mut Vec<Diagnostic>) {
    use crate::config::XwaylandAcceleration::{Auto, Off};

    match value.text {
        "auto" => config.xwayland_acceleration = Auto,
        "off" => config.xwayland_acceleration = Off,
        _ => errors.push(value.error("Invalid xwayland-acceleration.", "auto or off")),
    }
}

pub(super) fn vrr(value: Word) -> Result<crate::config::Vrr, Diagnostic> {
    crate::config::Vrr::parse(value.text)
        .ok_or_else(|| value.error("Invalid VRR policy.", "off, on or auto"))
}
