//! Lives in `wm_input_base`; its tests need the whole compositor.
pub(crate) use wm_input_base::input::pointer::frame_motion::*;

#[cfg(feature = "unit-tests")]
mod tests;
