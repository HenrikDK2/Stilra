//! Moving windows by dragging them lives in `wm_window_ops::drag`; its tests need the whole
//! compositor.

pub(crate) use wm_window_ops::drag::DragState;

pub(crate) mod float;
pub(crate) mod preview;
#[cfg(feature = "unit-tests")]
mod tests;
pub(crate) mod tile;
