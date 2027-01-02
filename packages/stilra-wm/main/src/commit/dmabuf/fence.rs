//! Lives in `wm_surface_proto::dmabuf_fence`; its tests need the whole compositor.

pub(crate) mod acquire;

#[cfg(feature = "unit-tests")]
use crate::render::direct::DirectState as _;
#[cfg(feature = "unit-tests")]
use crate::state::State;
#[cfg(feature = "unit-tests")]
use wm_surface_proto::dmabuf_fence::DmabufFenceStateOps as _;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_surface_proto::dmabuf_fence::DmabufFenceSurfaceOps;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_surface_proto::dmabuf_fence::FENCED_PER_CLIENT;

pub(crate) use wm_commit_model::readback::TOKEN;

/// Queues surface `index`'s commit behind its acquire fence, keeping main's scanout rule
/// for buffers a plane may hold.
#[cfg(feature = "unit-tests")]
pub(crate) trait DmabufFenceStateOps {
    fn defer_dma(
        &mut self,
        index: usize,
        callbacks: Option<usize>,
        tree: Option<&std::rc::Rc<wm_commit_model::queue::Tree>>,
    ) -> bool;
}

#[cfg(feature = "unit-tests")]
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
