//! X11 requests that change compositor windows: visibility, activation, unmap and destroy.

use crate::drag::DragState as _;
use crate::handlers::shell::foreign_toplevel::requests::ForeignRequestState as _;
use crate::window_management::arrange::ArrangeState as _;
use crate::window_management::layers::LayersState as _;
use crate::window_management::window::WindowState as _;
use stilra_x11::Event;
use stilra_x11::wm::Atoms;

use crate::state::State;

/// `window` was unmapped (`unmap`) or destroyed: releases keys routed to it and its surface.
pub(super) fn x_window_gone(state: &mut State, window: u32, unmap: bool) {
    let s = state;

    if let Some(surf) = s
        .surfaces
        .iter_mut()
        .find(|surf| surf.x.window == Some(window))
    {
        for (word, bits) in std::mem::take(&mut surf.x.pressed).into_iter().enumerate() {
            let mut bits = bits;

            while bits != 0 {
                let key = word * 64 + bits.trailing_zeros() as usize;
                bits &= bits - 1;

                if unmap {
                    s.x.events.push(crate::xwayland::RoutedKey {
                        window,
                        key: (key + 8) as u8,
                        mods: s.seat.mods[0] as u16,
                        time: 0,
                        down: false,
                    });
                }
            }
        }

        let id = surf.id;
        surf.x.window = None;
        surf.x.transient_minimized = false;
        s.model.remove(surf.id);

        if let Some(r) = surf.rect.take() {
            s.dirty.add(r);
        }

        surf.mapped = false;
        s.cancel_window_drag(id);
        s.arrange();
    }
}

/// Applies X11 client messages that change a managed window's visibility.
pub(super) fn handle_visibility_request(
    state: &mut State,
    atoms: &Atoms,
    window: u32,
    kind: u32,
    event: Event,
) -> bool {
    if kind != atoms.state && kind != atoms.change_state && kind != atoms.active {
        return false;
    }

    let Some(surface) = state.surfaces.iter().find(|surface| {
        surface.x.window == Some(window) && surface.mapped && !surface.x.override_redirect
    }) else {
        return false;
    };
    let id = surface.id;

    // Never allow X11 clients to mutate window visibility, focus, or urgency behind the lock.
    if state.session.lock.locked() {
        return true;
    }

    if atoms.iconic_request(event) {
        state.set_minimized(id, true);
        return true;
    }

    let minimized = state.minimized(surface);

    if let Some((_, minimized)) = atoms.state_request(event, atoms.hidden, minimized) {
        state.set_minimized(id, minimized);
    }

    if kind == atoms.active {
        let focus = x11_may_activate(state, id);

        stilra_log::info!(
            "surface",
            surface = id,
            "x11 activation {}",
            if focus { "focus" } else { "urgent" }
        );

        if focus {
            state.shell.activation.set_urgent(id, false);
            state.activate_toplevel(id);
        } else {
            state.panel.dirty |= state.shell.activation.set_urgent(id, true);
        }

        return true;
    }

    false
}

/// Whether an X11 `_NET_ACTIVE_WINDOW` request may move focus.
///
/// X11 has no activation tokens, so an X11 window may only move focus when the
/// session is unlocked, no screenshot overlay is active, and the currently
/// focused surface is already this window or belongs to the same X11 client
/// connection (`owner`, the server-assigned resource-ID base — never the
/// client-spoofable `_NET_WM_PID`).
fn x11_may_activate(state: &State, id: u32) -> bool {
    if state.session.lock.locked() || state.screenshot_overlay_active() {
        return false;
    }

    let Some(focused) = state.focused.as_ref() else {
        return false;
    };

    let Some(current) = state
        .surfaces
        .iter()
        .find(|surface| surface.obj == *focused)
    else {
        return false;
    };

    let Some(target) = state.surfaces.iter().find(|surface| surface.id == id) else {
        return false;
    };

    current.x.window.is_some()
        && (current.id == id || (target.x.owner != 0 && current.x.owner == target.x.owner))
}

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
