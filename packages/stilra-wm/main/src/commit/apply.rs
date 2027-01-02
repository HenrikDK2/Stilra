//! The pipeline lives in `wm_commit_apply`; this names the window manager behaviour it calls back.

use crate::input::pointer::motion::PointerMotionState as _;
use crate::state::State;
use crate::window_management::arrange::ArrangeState as _;
use crate::window_management::lifecycle::LifecycleState as _;
use wm_commit_apply::CommitHooks;

pub(crate) struct Hooks;

impl CommitHooks for Hooks {
    #[inline]
    fn unmap_surface(state: &mut State, index: usize) -> bool {
        state.unmap_surface(index)
    }

    #[inline]
    fn arrange_after_hint(state: &mut State) {
        state.arrange_after_hint();
    }

    #[inline]
    fn arrange_after_commit(state: &mut State, mapped_layer: Option<bool>) {
        state.arrange_after_commit(mapped_layer);
    }

    #[inline]
    fn layer_pointer_mapped(state: &mut State, exclusive: bool) {
        state.layer_pointer_mapped(exclusive);
    }
}

#[cfg(feature = "unit-tests")]
/// `State` operations of this module.
pub(crate) trait ApplyStateOps {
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

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn roleless_dmabuf_commit_retires_buffer() {
    use wayland_server::Resource;
    use wayland_server::protocol::wl_buffer::WlBuffer;
    use wm_buffer::dmabuf::Image;
    use wm_commit_apply::apply::{ApplyAttachStateOps as _, Pass};

    let mut scene = crate::testing::scene::Scene::new(1);
    let idx = scene.surface(0, 4);
    assert!(!scene.state.surfaces[idx].has_role());

    let client = scene.state.surfaces[idx].obj.client().unwrap();
    let dmabuf = client
        .create_resource::<WlBuffer, _, State>(
            &scene.display.handle(),
            1,
            Image::unmapped_for_test(),
        )
        .unwrap();
    scene.state.surfaces[idx].staged.buffer = wm_buffer::staged::Update::Set(dmabuf);

    let mut pass = Pass::default();
    let bounds = scene.state.bounds();
    assert!(
        scene
            .state
            .attach_buffer::<Hooks>(idx, &mut pass, (None, false), bounds)
    );
    assert!(scene.state.sync.release.pending());
}
