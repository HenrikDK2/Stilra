//! Moving windows by dragging them lives in `wm_window_ops::drag`; its tests need the whole
//! compositor.

pub(crate) use wm_window_ops::drag::DragState;

pub(crate) mod float;
#[cfg(feature = "unit-tests")]
mod tests;
