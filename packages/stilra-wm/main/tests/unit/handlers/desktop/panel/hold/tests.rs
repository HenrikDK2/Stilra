//! The notifications daemon learns about lock and share holds, and nothing else.

use stilra_protocols::server::panel::wm_panel_v1::WmPanelV1;
use wayland_server::{Client, Resource as _};
use wm::testing::internals::handlers::pass::PassState as _;
use wm_links::{panel_capture::PanelCaptureLive as _, panel_hold::PanelHoldStateLocal as _};
use wm_proto_base::handlers::desktop::panel::flush::PanelRequestState as _;
use wm_state::State;

use std::io::Read;
use std::os::unix::net::UnixStream;
use wm::testing::internals::user_data::Data;

/// Event opcode of `notification_hold` in `wm-panel-v1.xml`.
const NOTIFICATION_HOLD: u16 = 17;

/// A second client of the harness with its own stream.
fn extra_client(handle: &wayland_server::DisplayHandle, state: &State) -> (Client, UnixStream) {
    let (server, peer) = UnixStream::pair().unwrap();
    let origin = wm_capture_ops::policy::Origin::new(&server, &state.consent.policy);
    let mut handle = handle.clone();
    let client = handle
        .insert_client(server, std::sync::Arc::new(origin))
        .unwrap();

    (client, peer)
}

/// `(object, opcode, first argument)` of every event waiting on `stream`.
fn events(stream: &mut UnixStream) -> Vec<(u32, u16, u32)> {
    stream.set_nonblocking(true).unwrap();
    let mut bytes = Vec::new();
    let _ = stream.read_to_end(&mut bytes);
    let word = |at: usize| u32::from_ne_bytes(bytes[at..at + 4].try_into().unwrap());
    let mut found = Vec::new();
    let mut at = 0;

    while at < bytes.len() {
        let size = (word(at + 4) >> 16) as usize;
        let argument = if size > 8 { word(at + 8) } else { 0 };
        found.push((word(at), (word(at + 4) & 0xffff) as u16, argument));
        at += size;
    }

    found
}

#[stilra_unit::test]
fn companion_receives_hold_on_bind_and_on_lock_changes() {
    let (harness, _first) = wm::testing::PassHarness::new(false);
    let (mut display, mut state) = harness.into_parts();
    let handle = display.handle();
    let (client, mut stream) = extra_client(&handle, &state);
    let obj = client
        .create_resource::<WmPanelV1, Data<()>, State>(&handle, 7, Data(()))
        .unwrap();
    let object = obj.id().protocol_id();

    state.add_holder(obj);
    state.session.lock.set_locked(true);
    state.panel_capture_changed();
    state.flush_panel();
    state.session.lock.set_locked(false);
    state.panel_capture_changed();
    state.flush_panel();
    state.flush_client_events(&mut display).unwrap();

    let held: Vec<u32> = events(&mut stream)
        .into_iter()
        .inspect(|(id, opcode, _)| assert_eq!((*id, *opcode), (object, NOTIFICATION_HOLD)))
        .map(|(_, _, held)| held)
        .collect();
    assert_eq!(held, [0, 1, 0]);
}

#[stilra_unit::test]
fn unrelated_panel_changes_send_the_companion_nothing() {
    let (harness, _first) = wm::testing::PassHarness::new(false);
    let (mut display, mut state) = harness.into_parts();
    let handle = display.handle();
    let (client, mut stream) = extra_client(&handle, &state);
    let obj = client
        .create_resource::<WmPanelV1, Data<()>, State>(&handle, 7, Data(()))
        .unwrap();

    state.add_holder(obj);
    state.flush_client_events(&mut display).unwrap();
    assert_eq!(events(&mut stream).len(), 1);

    state.panel_capture_changed();
    state.flush_panel();
    state.flush_client_events(&mut display).unwrap();
    assert!(events(&mut stream).is_empty());
}
