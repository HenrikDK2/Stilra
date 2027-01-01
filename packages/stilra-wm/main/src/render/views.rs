//! Lives in `wm_render::views`; its tests need the whole compositor.

pub(crate) mod frame;

#[cfg(feature = "unit-tests")]
use crate::state::State;
#[cfg(feature = "unit-tests")]
use stilra_color::ColorDescription;
#[cfg(feature = "unit-tests")]
use wm_core::layout::Rect;

#[cfg(feature = "unit-tests")]
pub(crate) use frame::monitor_composed;
pub(crate) use wm_render::views::ViewsState;

#[cfg(feature = "unit-tests")]
mod tests;
