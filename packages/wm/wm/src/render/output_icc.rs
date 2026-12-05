//! ICC display profile of the output, read from the `icc` config key.

use super::output_color::{options, try_kernel};
use stilra_color::{IccProfile, Primaries};
use wm_core::config::ColorTuning;

/// Reference white used only to test that the profile keeps the fast SDR path.
const PROBE_WHITE: u16 = 203;

/// Measured primaries of the configured profile. An unreadable, unsupported or
/// too narrow profile logs why and leaves the output uncorrected.
pub(super) fn load_profile(tuning: &ColorTuning) -> Option<Primaries> {
    let path = tuning.icc.as_deref()?;

    let primaries = std::fs::read(path)
        .map_err(|error| error.to_string())
        .and_then(|data| IccProfile::parse(&data).map_err(|error| error.to_string()))
        .map(|profile| profile.primaries());

    match primaries {
        Ok(primaries) => {
            let display = Some(primaries);

            if try_kernel(PROBE_WHITE, options(tuning, None, display)).is_some() {
                return display;
            }

            eprintln!("icc {path}: display gamut does not cover sRGB, ignored");
        }
        Err(error) => eprintln!("icc {path}: {error}"),
    }

    None
}
