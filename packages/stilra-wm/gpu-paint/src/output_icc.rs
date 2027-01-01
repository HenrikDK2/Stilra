//! ICC display profile of the output, read from the `icc` config key.

use stilra_color::IccProfile;
pub use wm_kms_plan::sdr::read_profile;
use wm_settings::config::ColorTuning;
use wm_view_model::output_kernel::{options, try_kernel};

/// Reference white used only to test that the profile keeps the fast SDR path.
const PROBE_WHITE: u16 = 203;

/// Measured primaries of the configured profile for the PQ output. A too
/// narrow profile logs why and leaves the output uncorrected.
pub fn load_profile(tuning: &ColorTuning) -> Option<IccProfile> {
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
thread_local! { pub static PROFILE_LOADS: std::cell::Cell<usize> = const {std::cell::Cell::new(0)}; }
