//! Lives in `wm_xwayland_ops::visibility`; its tests need the whole compositor.

#[cfg(feature = "unit-tests")]
use crate::state::State;
#[cfg(feature = "unit-tests")]
use stilra_x11::{Event, wm::Atoms};
#[cfg(feature = "unit-tests")]
pub(crate) use wm_xwayland_ops::visibility::*;

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use crate::user_data::Data;
    use crate::window_management::lifecycle::LifecycleState as _;
    use std::os::unix::net::UnixStream;
    use std::sync::Arc;
    use wayland_server::protocol::wl_surface;

    fn make_state() -> (
        wayland_server::Display<State>,
        State,
        wayland_server::Client,
        [UnixStream; 2],
    ) {
        let (harness, peer) = crate::testing::PassHarness::new(false);
        let (display, state) = harness.into_parts();
        let mut handle = display.handle();
        let (server, client_peer) = UnixStream::pair().unwrap();
        let origin = crate::capture::policy::Origin::new(&server, &state.consent.policy);
        let client = handle.insert_client(server, Arc::new(origin)).unwrap();
        (display, state, client, [peer, client_peer])
    }

    fn add_surface(
        display: &wayland_server::Display<State>,
        state: &mut State,
        client: &wayland_server::Client,
        x_window: Option<u32>,
        owner: u32,
        pid: u32,
    ) -> (u32, wl_surface::WlSurface) {
        let handle = display.handle();
        let obj = client
            .create_resource::<wl_surface::WlSurface, _, State>(&handle, 6, Data(()))
            .unwrap();
        state.new_surface(obj.clone());
        let surf = state.surfaces.last_mut().unwrap();
        surf.mapped = true;
        surf.x.window = x_window;
        surf.x.owner = owner;
        surf.x.pid = pid;
        (surf.id, obj)
    }

    #[stilra_unit::test]
    fn x11_activation_requires_same_owner_focus_and_unlocked_session() {
        let (display, mut state, client, _peers) = make_state();
        let (_wl_id, wl_obj) = add_surface(&display, &mut state, &client, None, 0, 100);
        let (x_a1_id, x_a1_obj) = add_surface(
            &display,
            &mut state,
            &client,
            Some(0x0040_0001),
            0x0040_0000,
            200,
        );
        let (x_a2_id, _x_a2_obj) = add_surface(
            &display,
            &mut state,
            &client,
            Some(0x0040_0002),
            0x0040_0000,
            200,
        );
        // Distinct X11 client B spoofing client A's _NET_WM_PID (200).
        let (x_b_id, _x_b_obj) = add_surface(
            &display,
            &mut state,
            &client,
            Some(0x0080_0001),
            0x0080_0000,
            200,
        );

        // Native Wayland window focused: background X11 activation must be denied.
        state.focused = Some(wl_obj);
        assert!(!x11_may_activate(&state, x_a1_id));

        // X11 client A focused: same-owner window allowed; different-owner window
        // denied even when spoofing the same _NET_WM_PID.
        state.focused = Some(x_a1_obj);
        assert!(x11_may_activate(&state, x_a1_id));
        assert!(x11_may_activate(&state, x_a2_id));
        assert!(!x11_may_activate(&state, x_b_id));

        // While locked, even same-owner X11 activation and iconify/hidden requests are blocked.
        state.session.lock.set_locked(true);
        assert!(state.session.lock.locked());
        assert!(!x11_may_activate(&state, x_a2_id));

        let ids: Vec<u32> = (1..=Atoms::NAMES.len() as u32).collect();
        let atoms = Atoms::from_ids(&ids).unwrap();
        let active_event = Event::ClientMessage {
            window: 0x0040_0002,
            kind: atoms.active,
            format: 32,
            data: [1, 0, 0, 0, 0],
        };
        assert!(handle_visibility_request(
            &mut state,
            &atoms,
            0x0040_0002,
            atoms.active,
            active_event,
        ));
        assert!(!state.shell.activation.is_urgent(x_a2_id));
    }
}
