//! Lives in `wm_color_ops::color_control`; its tests need the whole compositor.
pub(crate) use wm_color_ops::color_control::keeping_colors;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_color_ops::color_control::set_reference_white;
