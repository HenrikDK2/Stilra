//! Lives in `wm_color_ops::color_control`; its tests need the whole compositor.
pub(crate) use wm_color_ops::color_control::keeping_colors;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_color_ops::color_control::panel_color_report;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_color_ops::color_control::set_brightness;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_color_ops::color_control::set_night_light;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_color_ops::color_control::set_reference_white;
