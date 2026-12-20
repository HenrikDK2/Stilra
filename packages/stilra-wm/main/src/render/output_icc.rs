//! ICC display profile of the output, read from the `icc` config key.

use super::output_color::{options, try_kernel};
use stilra_color::IccProfile;
use wm_core::config::ColorTuning;
pub(crate) use wm_kms::sdr::read_profile;

/// Reference white used only to test that the profile keeps the fast SDR path.
const PROBE_WHITE: u16 = 203;

/// Measured primaries of the configured profile for the PQ output. A too
/// narrow profile logs why and leaves the output uncorrected.
pub(super) fn load_profile(tuning: &ColorTuning) -> Option<IccProfile> {
    #[cfg(feature = "unit-tests")]
    PROFILE_LOADS.set(PROFILE_LOADS.get() + 1);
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

#[cfg(feature = "unit-tests")]
thread_local! { static PROFILE_LOADS: std::cell::Cell<usize> = const {std::cell::Cell::new(0)}; }

#[cfg(feature = "unit-tests")]
#[path = "output_icc_tests.rs"]
mod tests;
