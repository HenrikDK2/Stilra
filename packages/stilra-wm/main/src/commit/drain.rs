//! Lives in `wm_commit_apply::drain`; this supplies the window manager's hooks.

use crate::commit::apply::Hooks;
use crate::state::State;
#[cfg(feature = "unit-tests")]
use {
    std::os::fd::AsFd as _,
    stilra_sys_dmabuf::dmabuf::sync_file_ready,
    wayland_server::Resource,
    wm_buffer::dmabuf::Image,
    wm_commit_dmabuf::commit::CopyState,
    wm_commit_pixels::dmabuf::lease::recovery::DmabufLeaseRecoveryStateOps as _,
    wm_window::fence::gate_passed,
    wm_window::syncobj::{ShownAcquire, SyncobjSurfaceOps as _},
};

/// `State` operations of this module.
pub(crate) trait DrainStateOps {
    fn ready_dma(&mut self);

    #[cfg(feature = "unit-tests")]
    fn apply_ready_tree_with(
        &mut self,
        tree: &std::rc::Rc<wm_commit_model::queue::Tree>,
        recover: impl FnMut(&mut Self, usize) -> bool,
    ) -> bool;
}

impl DrainStateOps for State {
    #[inline]
    fn ready_dma(&mut self) {
        wm_commit_apply::drain::DrainStateOps::ready_dma::<Hooks>(self);
    }

    #[cfg(feature = "unit-tests")]
    fn apply_ready_tree_with(
        &mut self,
        tree: &std::rc::Rc<wm_commit_model::queue::Tree>,
        recover: impl FnMut(&mut Self, usize) -> bool,
    ) -> bool {
        wm_commit_apply::drain::DrainStateOps::apply_ready_tree_with::<Hooks>(self, tree, recover)
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
#[cfg(feature = "unit-tests")]
mod udmabuf_tests;
