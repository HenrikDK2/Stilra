use wm::internals::commit::apply::Hooks;
use wm_state::State;
#[stilra_unit::test]
fn roleless_dmabuf_commit_retires_buffer() {
    use wayland_server::Resource;
    use wayland_server::protocol::wl_buffer::WlBuffer;
    use wm_buffer::dmabuf::Image;
    use wm_commit_apply::apply::{ApplyAttachStateOps as _, Pass};

    let mut scene = stilra_journey::testing::scene::Scene::new(1);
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
