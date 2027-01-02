//! Lives in `wm_color_ops::sdr_output`; its tests need the whole compositor.
#[cfg(feature = "unit-tests")]
pub(crate) use wm_color_ops::sdr_output::configure;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_color_ops::sdr_output::set_temperature;
