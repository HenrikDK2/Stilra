//! Applies a window property reply (class, title, hints, frame extents...)
//! to the tracked X11 window.

use super::*;

/// Updates window `id` from the reply to a read of property `atom`.
pub(super) fn apply_property(
    windows: &mut HashMap<u32, Window>,
    atoms: &Atoms,
    state: &mut impl XwmHost,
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
                window.protocols.delete = list.iter().any(|id| id == atoms.delete);
                let take_focus = list.iter().any(|id| id == atoms.take_focus);

                if window.protocols.take_focus != take_focus {
                    window.protocols.take_focus = take_focus;
                    state.x().focus.mark_dirty(id);
                    state.x().windows_changed = true;
                }
            }
            Some(Metadata::Class { class, .. }) => {
                let class = wm_core_api::text::clamp_bytes(class);

                if window.class != class {
                    window.class.clear();
                    window.class.extend_from_slice(class);
                    window.changed.class = true;
                    state.x().windows_changed = true;
                }
            }
            Some(Metadata::StartupId(id)) => {
                window.startup_id = Some(id.to_owned());
                state.x().windows_changed = true;
            }
            None if atom == atoms.startup_id => window.startup_id = None,
            value if atom == atoms.name || atom == atoms.net_name => {
                window
                    .titles
                    .update(atom == atoms.net_name, value, state, id);
            }
            None if atom == atoms.transient => {
                state.x().windows_changed |= window.parent.take().is_some();
            }
            Some(Metadata::TransientFor(parent)) => {
                state.x().windows_changed |= window.parent != Some(parent);
                window.parent = Some(parent)
            }
            value
                if atom == atoms.window_type
                    || atom == atoms.normal_hints
                    || atom == atoms.motif =>
            {
                state.x().windows_changed |= window.update_sizing(atoms, atom, value);
            }
            value if atom == atoms.gtk_frame_extents || atom == atoms.net_frame_extents => {
                apply_extents(window, atom == atoms.gtk_frame_extents, value);
                state.x().windows_changed |= window.changed.extents;
            }
            Some(Metadata::Hints { flags, input, .. }) => {
                let accepts_focus = (flags & 1 != 0).then_some(input);

                if window.accepts_focus != accepts_focus {
                    window.accepts_focus = accepts_focus;
                    state.x().focus.mark_dirty(id);
                    state.x().windows_changed = true;
                }

                let urgent = flags & URGENCY_HINT != 0;
                window.changed.urgent |= urgent != window.urgent;
                window.urgent = urgent;
                state.x().windows_changed |= window.changed.urgent;
            }
            Some(Metadata::States(list)) => {
                window.states = list.iter().collect();
                apply_states(window, atoms, state);
            }
            None if atom == atoms.protocols => {
                if window.protocols.take_focus {
                    window.protocols.take_focus = false;
                    state.x().focus.mark_dirty(id);
                    state.x().windows_changed = true;
                }

                window.protocols.delete = false;
            }
            None if atom == atoms.class => {
                window.class.clear();
                window.changed.class = true;
                state.x().windows_changed = true;
            }
            None if atom == atoms.hints => {
                if window.accepts_focus.is_some() {
                    window.accepts_focus = None;
                    state.x().focus.mark_dirty(id);
                    state.x().windows_changed = true;
                }

                window.changed.urgent |= window.urgent;
                window.urgent = false;
                state.x().windows_changed |= window.changed.urgent;
            }
            None if atom == atoms.state => {
                state.x().windows_changed |= std::mem::take(&mut window.hints.modal);
                window.states.clear();
            }
            _ => {}
        }
    }

    Ok(())
}

fn apply_states(window: &mut Window, atoms: &Atoms, state: &mut impl XwmHost) {
    let modal = window.states.contains(&atoms.modal);
    state.x().windows_changed |= window.hints.modal != modal;
    window.hints.modal = modal;
    if window.serial.is_none()
        && window.legacy.is_none()
        && window.states.contains(&atoms.fullscreen)
    {
        window.requested_full = Some(true);
        state.x().windows_changed = true;
    }
}

fn apply_extents(window: &mut Window, gtk: bool, value: Option<Metadata<'_>>) {
    let old = window.extents();

    let extents = match value {
        Some(Metadata::FrameExtents(extents)) => Some(extents),
        _ => None,
    };

    if gtk {
        window.gtk_extents = extents;
    } else {
        window.net_extents = extents;
    }

    window.changed.extents |= window.extents() != old;
}

fn apply_pid(window: &mut Window, state: &mut impl XwmHost, id: u32, value: Option<Metadata<'_>>) {
    window.pid = match value {
        Some(Metadata::Pid(pid)) => pid,
        _ => 0,
    };

    state.pid_changed(id, window.pid);
}
