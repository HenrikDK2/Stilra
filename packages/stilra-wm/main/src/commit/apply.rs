//! The pipeline lives in `wm_commit_apply`; this names the window manager behaviour it calls back.

#[cfg(feature = "unit-tests")]
use crate::state::State;

pub(crate) use wm_lifecycle::hooks::WindowManager as Hooks;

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
