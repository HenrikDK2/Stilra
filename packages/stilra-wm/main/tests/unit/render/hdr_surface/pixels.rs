//! The pixel helpers live in `wm-scene`; these tests need the compositor harness.
pub(crate) mod tests;
use stilra_color::ColorDescription;
use wm_scene::pixels::{sdr_description, shadow_white};
use wm_state::State;
