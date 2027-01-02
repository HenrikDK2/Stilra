//! Liveness checks at the end of real Wayland dispatch batches.
use super::{Client, WindowId};
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use stilra_journey::testing::PassHarness;
use wayland_server::protocol::wl_output::WlOutput;
use wayland_server::{Display, Resource};
use wm_lifecycle::cleanup::LifecycleCleanupState as _;
use wm_lifecycle::pass::PassState as _;
use wm_state::State;

fn window() -> (Display<State>, State, Client) {
    let (harness, stream) = PassHarness::new(false);
    let (mut display, mut state) = harness.into_parts();
    let mut client = Client::connect(stream).unwrap();
    client.flush().unwrap();
    state.dispatch_clients(&mut display).unwrap();
    state.flush_client_events(&mut display).unwrap();
    client.dispatch().unwrap();
    client.create_window("cleanup", 0);
    client.flush().unwrap();
    state.dispatch_clients(&mut display).unwrap();
    assert!(state.surfaces[0].window.toplevel.is_some());
    assert!(!state.cleanup.destroyed);
    (display, state, client)
}

#[stilra_unit::test]
fn separate_releases_and_role_loss_leave_the_surface_alive() {
    let (mut display, mut state, client) = window();
    let seat = client.handlers.clipboard.seat.as_ref().unwrap();
    let keyboard = seat.get_keyboard(&client.queue.handle(), ());
    let pointer = seat.get_pointer(&client.queue.handle(), ());
    let mut dispatch = || {
        client.flush().unwrap();
        state.dispatch_clients(&mut display).unwrap();
        (state.seat.keyboards.len(), state.seat.pointers.len())
    };
    assert_eq!(dispatch(), (1, 1));
    keyboard.release();
    assert_eq!(dispatch(), (0, 1));
    pointer.release();
    assert_eq!(dispatch(), (0, 0));
    let window = client.window(WindowId(0));
    window.toplevel.destroy();
    dispatch();
    assert!(state.surfaces[0].window.toplevel.is_none());
    assert!(state.surfaces[0].obj.is_alive());
    window.xdg.destroy();
    window.surface.destroy();
    client.flush().unwrap();
    state.dispatch_clients(&mut display).unwrap();
    assert!(state.surfaces.is_empty());
}

#[stilra_unit::test]
fn disconnect_and_protocol_error_during_another_clients_request() {
    for protocol_error in [false, true] {
        let (mut display, mut state, client) = window();
        client.listen_for_input();
        client.flush().unwrap();
        state.dispatch_clients(&mut display).unwrap();
        assert_eq!(state.seat.keyboards.len(), 1);
        let (server, socket) = UnixStream::pair().unwrap();
        let origin = wm_capture::policy::Origin::new(&server, &state.consent.policy);
        display
            .handle()
            .insert_client(server, Arc::new(origin))
            .unwrap();
        let other = Client::connect(socket).unwrap();
        other.flush().unwrap();
        if protocol_error {
            client.window(WindowId(0)).surface.set_buffer_scale(0);
            client.flush().unwrap();
        } else {
            drop(client);
        }
        state.dispatch_clients(&mut display).unwrap();
        assert!(state.surfaces.is_empty());
        assert!(state.seat.keyboards.is_empty());
        assert!(state.seat.pointers.is_empty());
    }
}

#[stilra_unit::test]
fn server_destroy_is_visible_even_without_a_pending_request() {
    for pending in [false, true] {
        let (mut display, mut state, mut client) = window();
        let handle = display.handle();
        let output = state.surfaces[0]
            .obj
            .client()
            .unwrap()
            .create_resource::<WlOutput, _, State>(
                &handle,
                1,
                wm_dispatch_base::output_globals::OutputGlobal(1),
            )
            .unwrap();
        state.displays.wl.push(output.clone());
        handle
            .backend_handle()
            .destroy_object::<State>(&output.id())
            .unwrap();
        if pending {
            client.sync();
            client.flush().unwrap();
        }

        state.dispatch_clients(&mut display).unwrap();
        assert!(state.displays.wl.is_empty());
    }
}
