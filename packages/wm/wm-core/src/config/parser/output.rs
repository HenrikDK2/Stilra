//! Output block: HDR luminance settings and the output scale.

use super::*;

/// Reference white accepted by the output color pipeline, in nits.
const REFERENCE_WHITE_NITS: std::ops::RangeInclusive<u16> = 80..=1000;

/// Output scales accepted, in 120ths (0.5 to 4).
const SCALE_120: std::ops::RangeInclusive<u32> = 60..=480;

/// Parses a decimal scale into 120ths; `None` unless it is an exact
/// multiple of 1/120 inside `SCALE_120`.
fn scale_120(text: &str) -> Option<u32> {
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
    if key.text == "reference-white" {
        match value.int("reference white in nits", REFERENCE_WHITE_NITS) {
            Ok(nits) => config.reference_white = Some(nits),
            Err(problem) => errors.push(problem),
        }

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

    let setting = match key.text {
        "peak" => &mut config.peak_nits,
        "min" => &mut config.min_nits,
        _ => {
            errors.push(key.unknown(SETTING, &["reference-white", "peak", "min", "scale"]));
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
