//! Lives in `wm_surface_proto::dmabuf_fence`; its tests need the whole compositor.

pub(crate) mod acquire;

use crate::render::direct::DirectState as _;
use crate::state::State;
pub(crate) use acquire::gate_passed;
use wm_surface_proto::dmabuf_fence::DmabufFenceStateOps as _;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_surface_proto::dmabuf_fence::DmabufFenceSurfaceOps;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_surface_proto::dmabuf_fence::FENCED_PER_CLIENT;

pub(crate) use wm_commit_model::readback::TOKEN;

/// Queues surface `index`'s commit behind its acquire fence, keeping main's scanout rule
/// for buffers a plane may hold.
pub(crate) trait DmabufFenceStateOps {
    fn defer_dma(
        &mut self,
        index: usize,
        callbacks: Option<usize>,
        tree: Option<&std::rc::Rc<wm_commit_model::queue::Tree>>,
    ) -> bool;
}

impl DmabufFenceStateOps for State {
    #[inline]
    fn defer_dma(
        &mut self,
        index: usize,
        callbacks: Option<usize>,
        tree: Option<&std::rc::Rc<wm_commit_model::queue::Tree>>,
    ) -> bool {
        self.defer_dma_with(index, callbacks, tree, State::retain_candidate)
    }
}
