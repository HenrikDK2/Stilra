use std::os::unix::net::UnixStream;
use std::sync::Arc;
use wayland_server::protocol::wl_surface::WlSurface;
use wm::testing::internals::user_data::Data;
use wm_core::layout::Rect;
use wm_window_ops::lifecycle::LifecycleState as _;

#[stilra_unit::test]
fn buffer_placement_clamps_only_after_geometry_offsets_are_combined() {
    let (harness, _ordinary) = wm::testing::PassHarness::new(false);
    let (display, mut state) = harness.into_parts();
    let mut handle = display.handle();
    let (server, _peer) = UnixStream::pair().unwrap();
    let client = handle
        .insert_client(server, Arc::new(wm_window::spawn::PortalPeer))
        .unwrap();
    let surface = client
        .create_resource::<WlSurface, _, wm_state::State>(&handle, 6, Data(()))
        .unwrap();
    state.new_surface(surface);
    let surface = &mut state.surfaces[0];
    surface.image.w = 100;
    surface.image.h = 60;
    surface.content.pixels = Some(Rect::new(10, 12, 80, 40));

    assert_eq!(
        surface.buffer_rect_in(Rect::new(200, 100, 80, 40)),
        Rect::new(190, 88, 100, 60),
    );
    assert_eq!(
        surface.buffer_rect_in(Rect::new(i32::MIN, i32::MIN, 80, 40)),
        Rect::new(i32::MIN, i32::MIN, 100, 60),
    );

    surface.decoration.border = true;
    surface.window.anchor_buffer = (true, true);
    assert_eq!(
        surface.buffer_rect_in(Rect::new(200, 100, 120, 80)),
        Rect::new(230, 128, 100, 60),
    );
    assert_eq!(
        surface.buffer_rect_in(Rect::new(i32::MAX - 10, i32::MAX - 10, 40, 30)),
        Rect::new(i32::MAX - 60, i32::MAX - 32, 100, 60),
    );
    assert_eq!(
        surface.buffer_rect_in(Rect::new(i32::MIN + 10, i32::MIN + 10, 40, 30)),
        Rect::new(i32::MIN, i32::MIN, 100, 60),
    );
}
