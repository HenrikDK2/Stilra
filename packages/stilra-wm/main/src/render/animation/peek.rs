//! Lives in `wm_anim`; its tests need the whole compositor.

#[cfg(feature = "unit-tests")]
pub(crate) use wm_anim::peek::AnimationPeekState;
#[cfg(feature = "unit-tests")]
use {wm_core::layout::Rect, wm_state::State};

#[cfg(feature = "unit-tests")]
mod tests;
