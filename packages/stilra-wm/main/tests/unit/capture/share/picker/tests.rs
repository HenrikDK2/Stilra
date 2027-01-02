use wayland_server::Resource;
use wayland_server::protocol::wl_surface;
use wm::testing::internals::handlers::cleanup::LifecycleCleanupState as _;
use wm::testing::internals::user_data::Data;
use wm_capture_ops::share::picker::*;
use wm_state::State;
use wm_window_ops::lifecycle::LifecycleState as _;

#[stilra_unit::test]
fn restoration_keeps_focus_order_without_an_open_picker() {
    let (display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let first = state.surfaces[0].obj.clone();
    let second = state.surfaces[1].obj.clone();
    let serial = |s: &State, index: usize| s.view(&s.surfaces[index]).focus_serial;
    assert_eq!(serial(&state, 0), 0);
    for object in [&first, &second, &first] {
        state.focused = Some(object.clone());
        state.flush_share();
    }
    assert_eq!((serial(&state, 0), serial(&state, 1)), (3, 2));
    state.flush_share();
    state.focused = None;
    state.flush_share();
    assert_eq!(serial(&state, 0), 3);

    let handle = display.handle();
    let replacement = first
        .client()
        .unwrap()
        .create_resource::<wl_surface::WlSurface, _, State>(&handle, 1, Data(()))
        .unwrap();
    let old_id = state.surfaces[0].id;
    handle
        .backend_handle()
        .destroy_object::<State>(&first.id())
        .unwrap();
    state.cleanup();
    state.next_id = old_id;
    state.new_surface(replacement);
    assert_eq!((serial(&state, 0), serial(&state, 1)), (2, 0));
}
