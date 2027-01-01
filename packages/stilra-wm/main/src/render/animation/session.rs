//! Lives in `wm_render::animation::session`; its tests need the whole compositor.

pub(crate) use wm_render::animation::session::AnimationSessionState;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_render::animation::session::Start;

#[cfg(feature = "unit-tests")]
use crate::render::animation::login::AnimationLoginState as _;
#[cfg(feature = "unit-tests")]
use crate::state::State;
#[cfg(feature = "unit-tests")]
use std::time::Duration;
#[cfg(feature = "unit-tests")]
use stilra_color::Rgba;
#[cfg(feature = "unit-tests")]
use wm_core::config::Animations as Settings;
#[cfg(feature = "unit-tests")]
use wm_core::layout::Rect;

#[cfg(feature = "unit-tests")]
mod tests;
