//! The pipeline lives in `wm_commit_apply`; this names the window manager behaviour it calls back.

#[cfg(feature = "unit-tests")]
use crate::state::State;

pub use wm_lifecycle::hooks::WindowManager as Hooks;

#[cfg(feature = "unit-tests")]
/// `State` operations of this module.
pub trait ApplyStateOps {
    /// Applies a commit with the planes and colours of the monitor that shows the surface.
    fn apply_commit(&mut self, index: usize);
}

#[cfg(feature = "unit-tests")]
impl ApplyStateOps for State {
    #[inline]
    fn apply_commit(&mut self, index: usize) {
        wm_commit_apply::apply::apply_commit::<Hooks>(self, index);
    }
}
