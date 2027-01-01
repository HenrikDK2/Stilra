pub(crate) mod discard_image;
mod pixel_storage;
pub use pixel_storage::PixelStorage;

pub mod contracts;
mod cursor_shape;
mod foreign_links;
pub(crate) mod input_lock;
mod input_popups;
mod workspace_swipe;
pub use crate::output::outputs::Output;
pub(crate) use wm_state::ArrangeScratch;
pub(crate) use wm_state::IdLookups;
pub(crate) use wm_state::NestingError;
pub(crate) use wm_state::SurfaceIndex;
pub(crate) use wm_state::check_nesting;
#[cfg(feature = "unit-tests")]
mod place_tests;
pub(crate) use wm_state::Configure;
pub(crate) use wm_state::Decoration;
pub(crate) use wm_state::FocusIndicator;
pub(crate) use wm_state::InputRegionUpdate;
pub(crate) use wm_state::Material;
pub use wm_state::Surface;
pub(crate) use wm_state::output_bit;
pub use wm_surface_model::size_sync::SizeSync;
pub(crate) use wm_window::init;
pub(crate) use wm_window::surface_outputs;
#[cfg(feature = "unit-tests")]
mod tests;
pub(crate) mod time_scale;

pub use wm_state::State;
