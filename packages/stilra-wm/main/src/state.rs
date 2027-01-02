mod pixel_storage;
#[cfg(feature = "unit-tests")]
pub use pixel_storage::PixelStorage;

pub use crate::output::outputs::Output;
#[cfg(feature = "unit-tests")]
pub use wm_links::contracts;
pub(crate) use wm_state::NestingError;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_state::SurfaceIndex;
pub(crate) use wm_state::check_nesting;
#[cfg(feature = "unit-tests")]
mod place_tests;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_state::Configure;
pub(crate) use wm_state::InputRegionUpdate;
#[cfg(feature = "unit-tests")]
pub use wm_state::Surface;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_state::output_bit;
pub(crate) use wm_window::init;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_window::surface_outputs;
#[cfg(feature = "unit-tests")]
mod tests;
pub(crate) mod time_scale;

pub use wm_state::State;
