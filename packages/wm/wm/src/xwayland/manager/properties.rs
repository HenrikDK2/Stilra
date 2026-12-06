//! Applies a window property reply (class, title, hints, frame extents...)
//! to the tracked X11 window.

use super::*;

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
                window.pid = match value {
                    Some(Metadata::Pid(pid)) => pid,
                    _ => 0,
                };

                if let Some(surface) = state
                    .surfaces
                    .iter_mut()
                    .find(|surface| surface.xwindow == Some(id))
                    && surface.xpid != window.pid
                {
                    surface.xpid = window.pid;
                    state.panel.icons_dirty = true;
                }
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
                    state.xwindows_changed = true;
                }
            }
            value if atom == atoms.name || atom == atoms.net_name => {
                window
                    .titles
                    .update(atom == atoms.net_name, value, state, id);
            }
            None if atom == atoms.transient => {
                state.xwindows_changed |= window.parent.take().is_some();
            }
            Some(Metadata::TransientFor(parent)) => {
                state.xwindows_changed |= window.parent != Some(parent);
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
                state.xwindows_changed |= window.extents_changed;
            }
            Some(Metadata::Hints { flags, input, .. }) => {
                window.accepts_focus = (flags & 1 != 0).then_some(input);
                let urgent = flags & URGENCY_HINT != 0;
                window.urgent_changed |= urgent != window.urgent;
                window.urgent = urgent;
                state.xwindows_changed |= window.urgent_changed;
            }
            Some(Metadata::States(list)) => {
                window.states = list.iter().collect();

                if window.serial.is_none()
                    && window.legacy.is_none()
                    && window.states.contains(&atoms.fullscreen)
                {
                    window.requested_full = Some(true);
                    state.xwindows_changed = true;
                }
            }
            None if atom == atoms.protocols => {
                window.take_focus = false;
                window.delete = false;
            }
            None if atom == atoms.class => {
                window.class.clear();
                window.class_changed = true;
                state.xwindows_changed = true;
            }
            None if atom == atoms.hints => {
                window.accepts_focus = None;
                window.urgent_changed |= window.urgent;
                window.urgent = false;
                state.xwindows_changed |= window.urgent_changed;
            }
            None if atom == atoms.state => window.states.clear(),
            _ => {}
        }
    }

    Ok(())
}
