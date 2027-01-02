use std::os::unix::net::UnixStream;
use wayland_protocols_wlr::foreign_toplevel::v1::server::zwlr_foreign_toplevel_handle_v1::ZwlrForeignToplevelHandleV1;
use wayland_server::Resource as _;
use wm::testing::internals::handlers::desktop::panel::peek::toplevel_key;
use wm::testing::internals::user_data::Data;
use wm_state::State;

/// A panel names a window by its handle, for a peek and for a preview. A lookup through another
/// crate's `Data` finds nothing, which answers every preview with "source gone".
#[stilra_unit::test]
fn toplevel_handle_resolves_to_its_surface_and_generation() {
    let (harness, _first) = wm::testing::PassHarness::new(false);
    let (display, state) = harness.into_parts();
    let mut handle = display.handle();
    let (server, _peer) = UnixStream::pair().expect("socket pair");
    let origin = wm_capture_ops::policy::Origin::new(&server, &state.consent.policy);
    let client = handle
        .insert_client(server, std::sync::Arc::new(origin))
        .expect("second client");
    let object = client
        .create_resource::<ZwlrForeignToplevelHandleV1, Data<(u32, u64)>, State>(
            &handle,
            3,
            Data((7, 5)),
        )
        .expect("toplevel handle");
    let id = object.id().protocol_id();

    assert_eq!(toplevel_key(&client, &handle, id), Some((7, 5)));
    assert_eq!(toplevel_key(&client, &handle, 0), None);
}
