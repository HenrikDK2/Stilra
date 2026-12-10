//! Applies a window property reply (class, title, hints, frame extents...)
//! to the tracked X11 window.

use super::*;
use crate::{handlers::panel::Panel, state::Surface};

pub(super) fn mapped(window: &mut Window, panel: &mut Panel, surface: &Surface) -> Option<bool> {
    if !surface.x.override_redirect
        && let Some(token) = window.startup_id.take()
    {
        panel.launch_token_used(&token, surface.id, true, surface.app_id.as_deref());
    }

    window.requested_full.take()
}

/// Updates window `id` from the reply to a read of property `atom`.
pub(super) fn apply_property(
    windows: &mut HashMap<u32, Window>,
    atoms: &Atoms,
    state: &mut State,
    (id, atom): (u32, u32),
    reply: &stilra_x11::Reply<'_>,
) -> io::Result<()> {
    if let Some(window) = windows.get_mut(&id) {
        let property = reply.property()?;

        match atoms.metadata(atom, &property) {
            value if atom == atoms.pid => {
                apply_pid(window, state, id, value);
            }
            Some(Metadata::Protocols(list)) => {
                window.delete = list.iter().any(|id| id == atoms.delete);
                window.take_focus = list.iter().any(|id| id == atoms.take_focus);
            }
            Some(Metadata::Class { class, .. }) => {
                if window.class != class {
                    window.class.clear();
                    window.class.extend_from_slice(class);
                    window.class_changed = true;
                    state.x.windows_changed = true;
                }
            }
            Some(Metadata::StartupId(id)) => {
                window.startup_id = Some(id.to_owned());
                state.x.windows_changed = true;
            }
            None if atom == atoms.startup_id => window.startup_id = None,
            value if atom == atoms.name || atom == atoms.net_name => {
                window
                    .titles
                    .update(atom == atoms.net_name, value, state, id);
            }
            None if atom == atoms.transient => {
                state.x.windows_changed |= window.parent.take().is_some();
            }
            Some(Metadata::TransientFor(parent)) => {
                state.x.windows_changed |= window.parent != Some(parent);
                window.parent = Some(parent)
            }
            Some(Metadata::WindowTypes(list)) => {
                window.dialog = list
                    .iter()
                    .any(|id| id == atoms.dialog || id == atoms.utility)
            }
            value if atom == atoms.gtk_frame_extents || atom == atoms.net_frame_extents => {
                let old = window.extents();

                let extents = match value {
                    Some(Metadata::FrameExtents(extents)) => Some(extents),
                    _ => None,
                };

                if atom == atoms.gtk_frame_extents {
                    window.gtk_extents = extents;
                } else {
                    window.net_extents = extents;
                }

                window.extents_changed |= window.extents() != old;
                state.x.windows_changed |= window.extents_changed;
            }
            Some(Metadata::Hints { flags, input, .. }) => {
                window.accepts_focus = (flags & 1 != 0).then_some(input);
                let urgent = flags & URGENCY_HINT != 0;
                window.urgent_changed |= urgent != window.urgent;
                window.urgent = urgent;
                state.x.windows_changed |= window.urgent_changed;
            }
            Some(Metadata::States(list)) => {
                window.states = list.iter().collect();

                if window.serial.is_none()
                    && window.legacy.is_none()
                    && window.states.contains(&atoms.fullscreen)
                {
                    window.requested_full = Some(true);
                    state.x.windows_changed = true;
                }
            }
            None if atom == atoms.protocols => {
                window.take_focus = false;
                window.delete = false;
            }
            None if atom == atoms.class => {
                window.class.clear();
                window.class_changed = true;
                state.x.windows_changed = true;
            }
            None if atom == atoms.hints => {
                window.accepts_focus = None;
                window.urgent_changed |= window.urgent;
                window.urgent = false;
                state.x.windows_changed |= window.urgent_changed;
            }
            None if atom == atoms.state => window.states.clear(),
            _ => {}
        }
    }

    Ok(())
}

fn apply_pid(window: &mut Window, state: &mut State, id: u32, value: Option<Metadata<'_>>) {
    window.pid = match value {
        Some(Metadata::Pid(pid)) => pid,
        _ => 0,
    };

    if let Some(surface) = state
        .surfaces
        .iter_mut()
        .find(|surface| surface.x.window == Some(id))
        && surface.x.pid != window.pid
    {
        surface.x.pid = window.pid;
        crate::profile::surfaces::xwayland_identity(surface);
        state.panel.icons_dirty = true;
    }
}
