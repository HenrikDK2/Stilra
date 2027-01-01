mod pixel_storage;
pub use pixel_storage::PixelStorage;

pub(crate) mod access;
pub mod contracts;
pub(crate) mod init;
pub use crate::output::outputs::Output;
pub(crate) use wm_state::ArrangeScratch;
pub(crate) use wm_state::IdLookups;
pub(crate) use wm_state::MAX_NESTING_DEPTH;
pub(crate) use wm_state::NestingError;
pub(crate) use wm_state::SurfaceIndex;
pub(crate) use wm_state::check_nesting;
pub(crate) mod place;
pub(crate) mod surface_outputs;
pub(crate) use surface_outputs::output_bit;
pub(crate) use wm_state::Configure;
pub(crate) use wm_state::Decoration;
pub(crate) use wm_state::FocusIndicator;
pub(crate) use wm_state::InputRegionUpdate;
pub(crate) use wm_state::Material;
pub use wm_state::Surface;
pub use wm_surface_model::size_sync::SizeSync;
#[cfg(feature = "unit-tests")]
mod tests;
pub(crate) mod time_scale;

use crate::render::Damage;
use crate::spawn::Programs;
use crate::trace::Trace;

use std::io;

use wayland_server::protocol::wl_surface::WlSurface;

use wm_core::focus::Desktop;
use wm_core::layout::Layout;
use wm_core::layout::Rect;

pub use wm_state::State;
