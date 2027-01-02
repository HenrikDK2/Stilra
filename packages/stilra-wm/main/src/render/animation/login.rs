//! Lives in `wm_render::animation::login`; its tests need the whole compositor.

pub(crate) mod report;
pub(crate) use wm_render::animation::login::AnimationLoginState;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_render::animation::login::HOLD_NS;

#[cfg(feature = "unit-tests")]
mod tests;
