//! Output block: HDR luminance settings.

use super::*;

/// Reference white accepted by the output color pipeline, in nits.
const REFERENCE_WHITE_NITS: std::ops::RangeInclusive<u16> = 80..=1000;

/// Validates an `output` block setting and stores its luminance in `config`.
pub(super) fn setting(key: Word, value: Word, config: &mut Config, errors: &mut Vec<Diagnostic>) {
    if key.text == "reference-white" {
        match value.int("reference white in nits", REFERENCE_WHITE_NITS) {
            Ok(nits) => config.reference_white = Some(nits),
            Err(problem) => errors.push(problem),
        }

        return;
    }

    let setting = match key.text {
        "peak" => &mut config.peak_nits,
        "min" => &mut config.min_nits,
        _ => {
            errors.push(key.unknown(SETTING, &["reference-white", "peak", "min"]));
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
