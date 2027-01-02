//! Lives in `wm_anim`; its tests need the whole compositor.

#[cfg(feature = "unit-tests")]
pub(crate) use wm_anim::workspace_swipe::AnimationWorkspaceSwipeState;

#[cfg(feature = "unit-tests")]
mod tests;
