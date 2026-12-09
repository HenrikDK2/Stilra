//! ICC display profile of the output, read from the `icc` config key.

use super::output_color::{options, try_kernel};
use stilra_color::IccProfile;
use wm_core::config::ColorTuning;

/// Reference white used only to test that the profile keeps the fast SDR path.
const PROBE_WHITE: u16 = 203;

/// The configured profile. An unreadable or unsupported file logs why and
/// leaves the output uncorrected.
pub(crate) fn read_profile(tuning: &ColorTuning) -> Option<IccProfile> {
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

/// Measured primaries of the configured profile for the PQ output. A too
/// narrow profile logs why and leaves the output uncorrected.
pub(super) fn load_profile(tuning: &ColorTuning) -> Option<IccProfile> {
    let profile = read_profile(tuning)?;
    let display = Some(profile.primaries());

    if try_kernel(PROBE_WHITE, options(tuning, None, display, None)).is_some() {
        return Some(profile);
    }

    let path = tuning.icc.as_deref().unwrap_or_default();
    stilra_log::warn!(
        "app",
        "icc {path}: display gamut does not cover sRGB, ignored"
    );

    None
}
