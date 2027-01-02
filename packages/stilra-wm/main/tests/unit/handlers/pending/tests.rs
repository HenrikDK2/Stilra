//! Recognition of surface-bound user data by the pending-state marking
//! (`handlers/pending.rs`): each surface-bearing type resolves and every wl_surface
//! request except `frame` and `commit` marks. The source-wide completeness rules are in
//! `tests/unit/user_data.rs`.

use std::{os::unix::net::UnixStream, sync::Arc};
use wayland_protocols::xdg::shell::server::xdg_toplevel::XdgToplevel;
use wayland_server::Resource;
use wayland_server::protocol::wl_callback::WlCallback;
use wayland_server::protocol::wl_surface::{self, WlSurface};
use wm::internals::user_data::Data;
use wm_dispatch_base::pending::{buffers, target};
use wm_shell_model::positioner::Positioner;
use wm_shell_proto::toplevel::{OfToplevel, Toplevel};
use wm_state::State;

#[stilra_unit::test]
fn wl_surface_requests_mark_except_frame_and_commit() {
    let interface = <WlSurface as Resource>::interface();

    for (opcode, request) in interface.requests.iter().enumerate() {
        let clean = matches!(request.name, "frame" | "commit");

        assert_eq!(
            buffers(opcode as u16),
            !clean,
            "wl_surface.{} must {}mark pending state",
            request.name,
            if clean { "not " } else { "" }
        );
    }
}

/// Each user data type that binds a surface must name it: an unrecognised one lets the
/// callback-only fast path drop what the object's requests staged.
#[stilra_unit::test]
fn every_surface_bearing_type_is_recognised() {
    let (harness, _ordinary) = stilra_journey::testing::PassHarness::new(false);
    let (display, _state) = harness.into_parts();
    let mut handle = display.handle();
    let (server, _peer) = UnixStream::pair().unwrap();
    let client = handle
        .insert_client(server, Arc::new(wm_window::spawn::PortalPeer))
        .unwrap();
    let surface = client
        .create_resource::<WlSurface, _, State>(&handle, 6, wm_lifecycle::Data(()))
        .unwrap();
    let toplevel = client
        .create_resource::<XdgToplevel, _, State>(&handle, 6, Toplevel::new(surface.clone()))
        .unwrap();
    let other = client
        .create_resource::<WlCallback, _, State>(&handle, 1, wm_lifecycle::Data(()))
        .unwrap();
    let bound = Some(surface.clone());

    // wl_surface itself, by its interface.
    assert_eq!(
        target(&surface, &Data(()), wl_surface::REQ_ATTACH_OPCODE),
        bound
    );
    assert_eq!(
        target(&other, &Data(surface.clone()), 0),
        bound,
        "WlSurface data"
    );
    let popup = Data((surface.clone(), Positioner::default()));
    assert_eq!(target(&other, &popup, 0), bound, "(WlSurface, Positioner)");
    let role = Toplevel::new(surface);
    assert_eq!(target(&toplevel, &role, 0), bound, "Toplevel data");
    assert_eq!(
        target(&other, &wm_shell_proto::Data(OfToplevel(toplevel)), 0),
        bound,
        "XdgToplevel data"
    );
    assert_eq!(target(&other, &Data(()), 0), None);
}
