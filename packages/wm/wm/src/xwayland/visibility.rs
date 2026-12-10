//! X11 requests that change compositor windows: visibility, activation, unmap and destroy.

use stilra_x11::{Event, wm::Atoms};

use crate::state::State;

impl State {
    /// `window` was unmapped (`unmap`) or destroyed: releases keys routed to it and its surface.
    pub(super) fn x_window_gone(&mut self, window: u32, unmap: bool) {
        let s = self;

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
            state.activation.set_urgent(id, false);
            state.activate_toplevel(id);
        } else {
            state.panel.dirty |= state.activation.set_urgent(id, true);
        }

        return true;
    }

    false
}

/// Whether an X11 `_NET_ACTIVE_WINDOW` request may move focus. The screenshot
/// overlay keeps focus regardless. A window under a `silent` app rule must
/// not pull focus on its own, and X11 has no tokens, so like an untokened
/// `xdg_activation` request it only counts when the target is focused already
/// or its process owns the focused window. Other windows keep activating.
fn x11_may_activate(state: &State, id: u32) -> bool {
    if state.screenshot_overlay_active() {
        return false;
    }

    let silent = state
        .surfaces
        .iter()
        .find(|surface| surface.id == id)
        .and_then(|surface| surface.placement(&state.apps))
        .is_some_and(|rule| rule.silent);

    if !silent {
        return true;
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

    current.id == id || (target.x.pid != 0 && current.x.pid == target.x.pid)
}
