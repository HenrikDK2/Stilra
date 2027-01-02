//! Lives in `wm_commit_apply::subsurfaces`; this supplies the window manager's hooks.

#[cfg(feature = "unit-tests")]
use super::{State, WlSurface};
#[cfg(feature = "unit-tests")]
use crate::commit::apply::Hooks;

#[cfg(feature = "unit-tests")]
/// `State` operations of this module.
pub trait SubsurfacesStateOps {
    /// wl_surface.commit: a commit carrying only frame callbacks skips the apply path
    /// (`commit/fast.rs`); any other caches or applies the pending state.
    fn commit(&mut self, obj: &WlSurface);

    fn commit_tree(&mut self, root: &WlSurface, cached: bool);
}

#[cfg(feature = "unit-tests")]
impl SubsurfacesStateOps for State {
    #[inline]
    fn commit(&mut self, obj: &WlSurface) {
        wm_commit_apply::subsurfaces::SubsurfacesStateOps::commit::<Hooks>(self, obj);
    }

    #[inline]
    fn commit_tree(&mut self, root: &WlSurface, cached: bool) {
        wm_commit_apply::subsurfaces::SubsurfacesStateOps::commit_tree::<Hooks>(self, root, cached);
    }
}
