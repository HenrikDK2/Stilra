//! `status --verbose` facts of a running HDR output.

use crate::render::output_color::{OutputColor, gamut_text};
use wm_core::config::HdrMetadata;

/// `status --verbose` facts of a running HDR output, one per line.
pub(super) fn diagnostics(color: &OutputColor, committed: Vec<String>) -> Vec<String> {
    let xy = |[x, y]: [f64; 2]| format!("({x:.4},{y:.4})");
    let luminance = &color.description.luminance;

    let (cll, fall) = match color.tuning.metadata {
        HdrMetadata::Average => {
            let average = color
                .frame_average
                .unwrap_or_else(|| f64::from(luminance.reference_white));
            let nits = format!("{}", average.round());

            (nits.clone(), nits)
        }
        HdrMetadata::Content => (
            format!("{}", luminance.max.round()),
            format!("{}", luminance.reference_white.round()),
        ),
        HdrMetadata::None => ("0".into(), "0".into()),
    };

    let mut lines = vec![match &color.edid_primaries {
        Some([red, green, blue, white]) => format!(
            "edid primaries R{} G{} B{} W{}",
            xy(*red),
            xy(*green),
            xy(*blue),
            xy(*white)
        ),
        None => "edid primaries none".to_owned(),
    }];

    lines.push(format!("gamut {}", gamut_text(&color.native)));
    lines.push(format!(
        "frame-average raw {} nits",
        color
            .frame_average
            .map_or("-".to_owned(), |nits| format!("{nits:.1}"))
    ));
    lines.push(format!(
        "peak {} nits min {} nits",
        luminance.max, luminance.min
    ));
    lines.push(format!(
        "metadata {:?} MaxCLL={cll} MaxFALL={fall}",
        color.tuning.metadata
    ));
    lines.push(format!("vividness {}%", color.tuning.vividness));

    lines.extend(committed);
    lines.push("cursor software (the plane bypasses PQ)".to_owned());

    lines
}
