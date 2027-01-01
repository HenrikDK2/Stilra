//! Lives in `wm_color_ops::night_light`; its tests need the whole compositor.
pub(crate) use wm_color_ops::night_light::TOKEN;
pub(crate) use wm_color_ops::night_light::night_fired;

#[cfg(feature = "unit-tests")]
mod tests;

#[cfg(feature = "unit-tests")]
use stilra_color::NEUTRAL_KELVIN;
#[cfg(feature = "unit-tests")]
use wm_color_ops::night_light::fade::{advance_night, set_night_kelvin};
#[cfg(feature = "unit-tests")]
pub(crate) use wm_color_ops::night_light::night_temperature;
#[cfg(feature = "unit-tests")]
use wm_core::config::NightLight;
#[cfg(feature = "unit-tests")]
use wm_view_model::night_light::Fade;
