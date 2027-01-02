//! Window animations: open, close, retile, workspace slides and border fades.
//!
//! Tracks advance once per draw on the existing frame clock (`State::animate`).
//! While any track runs, `State::pending_callbacks` keeps that clock ticking; with
//! none left, nothing wakes.

pub(crate) mod advance;
mod ghost;
pub(crate) mod hooks;
pub(crate) use wm_anim::indicator;
pub(crate) mod login;
pub(crate) mod peek;
pub(crate) use wm_anim::preview;
pub(crate) mod session;
pub(crate) mod workspace_swipe;
pub(crate) use wm_state::anim::swipe::PreviewEnd;
