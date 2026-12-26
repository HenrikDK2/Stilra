//! The SDR output transform of the color tuning (brightness, night light, ICC profile),
//! shared by the CRTC gamma/CTM plan and the renderer's SDR output stage.

use stilra_color::{ColorDescription, IccProfile, Options, Transform};
use wm_settings::config::ColorTuning;

/// The configured profile. An unreadable or unsupported file logs why and
/// leaves the output uncorrected.
pub fn read_profile(tuning: &ColorTuning) -> Option<IccProfile> {
    let path = tuning.icc.as_deref()?;

    let profile = std::fs::read(path)
        .map_err(|error| error.to_string())
        .and_then(|data| IccProfile::parse(&data).map_err(|error| error.to_string()));

    match profile {
        Ok(profile) => Some(profile),
        Err(error) => {
            stilra_log::warn!("app", "icc {path}: {error}");

            None
        }
    }
}

/// The stage changes pixels: dimmed, night shifted or profiled.
pub fn needed(tuning: &ColorTuning, profile: &Option<IccProfile>) -> bool {
    tuning.brightness < 100 || tuning.night.is_some() || profile.is_some()
}

/// The stage changes pixels now: like [`needed`], but the night light counts
/// only while it shows a temperature (`night_shown`), not merely configured.
pub fn needed_now(tuning: &ColorTuning, profile: &Option<IccProfile>, night_shown: bool) -> bool {
    tuning.brightness < 100 || night_shown || profile.is_some()
}

/// Content (gamma 2.2 sRGB) to output transform of the tuning.
pub fn transform(
    tuning: &ColorTuning,
    temperature: Option<f32>,
    profile: &Option<IccProfile>,
) -> Transform {
    let content = ColorDescription::default();
    let white = content.luminance.reference_white;

    // Output white is the content white divided by the brightness share, so a
    // signal of 1.0 lands at that share of full drive.
    let output_white = white * 100. / f32::from(tuning.brightness.max(1));
    let mut display = content;
    display.luminance.reference_white = output_white;
    display.luminance.max = output_white.max(white);

    if let Some(profile) = profile {
        display.primaries = profile.primaries();
    }

    let options = Options {
        vividness: f32::from(tuning.vividness) / 100.,
        temperature,
        display: None,
        native: None,
    };

    Transform::new(&content, &display, options)
}
