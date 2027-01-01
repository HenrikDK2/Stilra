//! Capture exclusions live in `wm-scene`; these tests need the compositor harness.
#[cfg(feature = "unit-tests")]
mod anim_tests;
#[cfg(feature = "unit-tests")]
mod tests;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_scene::exclude::{ApplyExclusions, Exclusions};
#[cfg(feature = "unit-tests")]
use wm_scene::exclude::{Scene, opaque_area};
