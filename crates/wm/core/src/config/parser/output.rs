use super::*;
pub(super) fn setting(key: Word, value: Word, c: &mut Config, errors: &mut Vec<Diagnostic>) {
    if key.text == "reference-white" {
        match value.text.parse() {
            Ok(n @ 80..=1000) => c.reference_white = Some(n),
            _ => errors.push(value.error("Enter reference white in nits.", "80 to 1000")),
        }
        return;
    }
    let setting = match key.text {
        "peak" => &mut c.peak_nits,
        "min" => &mut c.min_nits,
        _ => {
            errors.push(key.unknown(SETTING, &["reference-white", "peak", "min"]));
            return;
        }
    };
    match value.text.parse::<f64>() {
        Ok(n) if n.is_finite() && n >= 0. && (key.text == "min" || n > 0.) => *setting = Some(n),
        _ => errors.push(value.error("Invalid luminance.", "nits")),
    }
}
