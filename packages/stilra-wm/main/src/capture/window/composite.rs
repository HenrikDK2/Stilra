//! The composite lives in `wm-capture-window`; its tests need the compositor harness.

#[cfg(feature = "unit-tests")]
mod tests;

#[cfg(feature = "unit-tests")]
use wm_capture_window::composite::*;
#[cfg(feature = "unit-tests")]
use wm_capture_window::tree::Member;
#[cfg(feature = "unit-tests")]
use {crate::state::Surface, wm_core::layout::Rect};
