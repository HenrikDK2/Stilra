//! Named `output NAME { ... }` blocks: state, scale, position, mode and HDR
//! of one output.

use super::output::scale_120;
use super::*;
use crate::config::{Mode, NamedOutput};

const NAMED_OUTPUT_SETTINGS: &[&str] = &[
    "enabled",
    "scale",
    "position",
    "mode",
    "hdr",
    "vrr",
    "transform",
];

/// Largest logical coordinate accepted for `position`.
const POSITION_LIMIT: i32 = 65_535;

/// Largest mode side accepted, in pixels.
const MODE_SIDE: std::ops::RangeInclusive<i32> = 1..=16_384;

/// Validates a setting of a named `output NAME { }` block and stores it in
/// that output's entry. `enabled = no` turns the output off (unplugged
/// until enabled again).
pub(super) fn named_setting(
    name: &str,
    key: Word,
    value: Word,
    config: &mut Config,
    errors: &mut Vec<Diagnostic>,
) {
    let index = match config.named_outputs.iter().position(|o| o.name == name) {
        Some(index) => index,
        None => {
            config.named_outputs.push(NamedOutput::new(name));
            config.named_outputs.len() - 1
        }
    };

    let output = &mut config.named_outputs[index];

    let result = match key.text {
        "enabled" => value
            .flag("an output state", "yes", "no")
            .map(|enabled| output.enabled = enabled),
        "vrr" => super::output::vrr(value).map(|policy| output.vrr = Some(policy)),
        "transform" => stilra_scale::Transform::parse(value.text)
            .ok_or_else(|| {
                value.error(
                    "Invalid transform.",
                    "normal, 90, 180, 270, flipped, flipped-90, flipped-180 or flipped-270",
                )
            })
            .map(|transform| output.transform = transform),
        "hdr" => value
            .flag("an HDR setting", "yes", "no")
            .map(|hdr| output.hdr = Some(hdr)),
        "scale" => match scale_120(value.text) {
            Some(scale) => {
                output.scale_120 = Some(scale);
                Ok(())
            }
            None => Err(value.error(
                "Invalid scale.",
                "a number from 0.5 to 4 in steps of 1/120, like 1, 1.25, 1.5 or 2",
            )),
        },
        "position" => position(value).map(|position| output.position = Some(position)),
        "mode" => mode(value).map(|mode| output.mode = Some(mode)),
        _ => Err(key.unknown(SETTING, NAMED_OUTPUT_SETTINGS)),
    };

    if let Err(problem) = result {
        errors.push(problem);
    }
}

/// Parses `X,Y` in logical pixels.
fn position(value: Word) -> Result<(i32, i32), Diagnostic> {
    let range = -POSITION_LIMIT..=POSITION_LIMIT;
    let parsed = value.text.split_once(',').and_then(|(x, y)| {
        let x = x.trim().parse::<i32>().ok()?;
        let y = y.trim().parse::<i32>().ok()?;

        (range.contains(&x) && range.contains(&y)).then_some((x, y))
    });

    parsed.ok_or_else(|| value.error("Invalid position.", "X,Y in logical pixels, like 1920,0"))
}

/// Parses `WxH` or `WxH@Hz` (Hz may have decimals, like 59.94).
fn mode(value: Word) -> Result<Mode, Diagnostic> {
    let (size, refresh) = match value.text.split_once('@') {
        Some((size, refresh)) => (size, Some(refresh)),
        None => (value.text, None),
    };

    let parsed = size.split_once('x').and_then(|(width, height)| {
        let width = width.parse::<i32>().ok()?;
        let height = height.parse::<i32>().ok()?;

        if !MODE_SIDE.contains(&width) || !MODE_SIDE.contains(&height) {
            return None;
        }

        let refresh_mhz = match refresh {
            Some(text) => Some(refresh_mhz(text)?),
            None => None,
        };

        Some(Mode {
            width,
            height,
            refresh_mhz,
        })
    });

    let expected = "WIDTHxHEIGHT or WIDTHxHEIGHT@HZ, like 2560x1440@144";

    parsed.ok_or_else(|| value.error("Invalid mode.", expected))
}

/// Refresh rate in millihertz from a decimal Hz value (1 to 1000 Hz).
fn refresh_mhz(text: &str) -> Option<i32> {
    let hz = text.parse::<f64>().ok()?;

    if !(1.0..=1000.0).contains(&hz) {
        return None;
    }

    Some((hz * 1000.).round() as i32)
}
