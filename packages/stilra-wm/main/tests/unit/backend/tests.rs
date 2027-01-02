use stilra_sys::event::Poll;
use wm::internals::backend::draw;
use wm_backend_loop::headless;

/// A console switch drops the KMS session, so nobody else releases buffers meanwhile.
#[stilra_unit::test]
fn buffers_replaced_while_another_session_has_the_display_are_released() {
    let mut scene = stilra_journey::testing::scene::Scene::new(1);
    let poll = Poll::new().unwrap();
    let mut headless = headless::Events::new(&poll, 60, None, None, false).unwrap();

    for _ in 0..3 {
        let buffer = scene.test_buffer(0);
        let id = wayland_server::Resource::id(&buffer).protocol_id();
        scene.state.sync.release.retire(Some(buffer));
        draw(
            (&mut None, &mut headless),
            (&mut scene.state, &poll),
            true,
            None,
        )
        .unwrap();
        assert_eq!(scene.released(), [(0, id)]);
    }
}
