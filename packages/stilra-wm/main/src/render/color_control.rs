//! Lives in `wm_color_ops::color_control`; its tests need the whole compositor.
#[cfg(feature = "unit-tests")]
pub(crate) use wm_color_ops::color_control::panel_color_report;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_color_ops::color_control::set_reference_white;
pub(crate) use wm_color_ops::color_control::{keeping_colors, set_brightness, set_night_light};
