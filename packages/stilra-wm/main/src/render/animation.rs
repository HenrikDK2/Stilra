//! Window animations: open, close, retile, workspace slides and border fades.
//!
//! Tracks advance once per draw on the existing frame clock (`State::animate`).
//! While any track runs, `State::pending_callbacks` keeps that clock ticking; with
//! none left, nothing wakes.

pub(crate) mod advance;
#[cfg(feature = "unit-tests")]
mod focus_tests;
#[cfg(feature = "unit-tests")]
mod fullscreen_tests;
mod ghost;
pub(crate) mod hooks;
pub(crate) use wm_anim::indicator;
pub(crate) mod login;
#[cfg(feature = "unit-tests")]
use wm_view_model::animation_path as path;
pub(crate) mod peek;
pub(crate) use wm_anim::preview;
pub(crate) mod session;
pub(crate) mod workspace_swipe;
#[cfg(feature = "unit-tests")]
pub(crate) use preview::Zone;
pub(crate) use wm_state::anim::swipe::PreviewEnd;

#[cfg(feature = "unit-tests")]
pub(crate) use ghost::Ghost;
#[cfg(feature = "unit-tests")]
pub use path::Visual;

#[cfg(feature = "unit-tests")]
pub(crate) use wm_state::anim::Clock;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_state::anim::{HOLD_NS, Track};
#[cfg(feature = "unit-tests")]
use wm_view_model::animation_path::Path;
