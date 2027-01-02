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
pub fn handle_visibility_request(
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
pub fn x11_may_activate(state: &State, id: u32) -> bool {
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
