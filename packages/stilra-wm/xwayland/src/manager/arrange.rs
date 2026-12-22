use super::window_state::configure_managed;
use super::*;
use crate::Reconcile;

impl Manager {
    pub fn sync(&mut self, host: &mut impl XwmHost, poll: &Poll) -> io::Result<()> {
        self.publish_settings(host)?;
        self.publish_primary(host)?;

        let Some(a) = &self.atoms else {
            return self.flush(poll);
        };

        self.selection
            .expire(&mut self.conn, poll, stilra_sys::time::monotonic_ns())?;
        self.selection.prune_disallowed(
            &mut self.conn,
            poll,
            host.x_clipboard_allowed(),
            host.locked(),
        )?;
        self.selection.writes(host, poll);

        if host.take_native_changed() {
            let native = host.has_native_text();

            if native || self.selection.remote == self.owner {
                self.selection.remote = if native { self.owner } else { 0 };
                self.conn.set_selection_owner(
                    if native { self.owner } else { 0 },
                    a.clipboard,
                    0,
                )?;
            }
        }

        let focus = if host.x().windows_changed {
            let focus = self.reconcile(host)?;
            host.x().windows_changed = false;
            focus
        } else {
            self.focused
        };
        self.focused = focus;

        for key in host.x().events.drain(..) {
            let mut event = [0; 32];
            event[0] = if key.down { 2 } else { 3 };
            event[1] = key.key;
            event[4..8].copy_from_slice(&key.time.to_le_bytes());
            event[8..12].copy_from_slice(&self.root.to_le_bytes());
            event[12..16].copy_from_slice(&key.window.to_le_bytes());
            event[28..30].copy_from_slice(&key.mods.to_le_bytes());
            event[30] = 1;
            self.conn
                .send_event(key.window, if key.down { 1 } else { 2 }, &event)?;
        }

        self.sync_focus(host)?;
        let a = interned(&self.atoms);
        let time = host.x().focus.time();

        for id in host.x().close.drain(..) {
            let Some(w) = self.windows.get(&id) else {
                continue;
            };

            if w.protocols.delete {
                a.delete_window(&mut self.conn, id, time)?;
            } else {
                self.conn.kill_client(id)?;
            }
        }

        self.flush(poll)
    }

    /// Lets the compositor pair and place surfaces, then configures the managed X windows
    /// to match. Returns the X window holding focus, zero for none.
    fn reconcile(&mut self, host: &mut impl XwmHost) -> io::Result<u32> {
        let setup = self.conn.setup().ok_or(io::ErrorKind::InvalidData)?;
        let resource_mask = setup.resource_mask;
        let placement = host.reconcile(Reconcile {
            windows: &mut self.windows,
            peer: &self.peer,
            resource_mask,
        });
        let a = interned(&self.atoms);
        let xscale = host.xscale();

        for managed in placement.managed {
            let id = managed.window;
            let Some(w) = self.windows.get_mut(&id) else {
                continue;
            };

            configure_managed(&mut self.conn, id, w, managed.content, xscale)?;

            if let Some((iconic, full, floating)) = managed.state {
                let maximized = w.maximized.map(|old| if iconic { old } else { !floating });

                if w.iconic != Some(iconic) {
                    a.set_iconic(&mut self.conn, id, iconic)?;
                }

                if w.update_states(a, iconic, full, maximized) {
                    a.set_window_states(&mut self.conn, id, &w.states, &mut self.scratch)?;
                }
            }
        }

        Ok(placement.focus)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct FocusPlan {
    pub(super) set_input_focus: u32,
    pub(super) take_focus: bool,
    pub(super) set_active: bool,
}

pub(super) fn focus_plan(
    prev_focused: u32,
    focus: u32,
    window: Option<&Window>,
    dirty: bool,
) -> Option<FocusPlan> {
    let changed = focus != prev_focused;

    if !changed && !(focus != 0 && dirty) {
        return None;
    }

    if focus == 0 {
        return Some(FocusPlan {
            set_input_focus: 0,
            take_focus: false,
            set_active: true,
        });
    }

    let accepts = window.is_none_or(|w| w.accepts_focus != Some(false));
    let take_focus = window.is_some_and(|w| w.protocols.take_focus);

    // A late InputHint=false must also clear focus previously assigned directly.
    let set_input_focus = if accepts { focus } else { 0 };

    Some(FocusPlan {
        set_input_focus,
        take_focus,
        set_active: changed,
    })
}

#[cfg(test)]
mod tests {
    use super::{FocusPlan, Protocols, Window, focus_plan};

    fn win(accepts_focus: Option<bool>, take_focus: bool) -> Window {
        Window {
            accepts_focus,
            protocols: Protocols {
                take_focus,
                ..Protocols::default()
            },
            ..Window::default()
        }
    }

    #[test]
    fn focus_plan_handles_all_icccm_models() {
        // Unchanged & clean -> no-op.
        assert_eq!(
            focus_plan(10, 10, Some(&win(Some(true), false)), false),
            None
        );

        // Unfocus -> SetInputFocus(None = 0), never PointerRoot (1).
        assert_eq!(
            focus_plan(10, 0, None, false),
            Some(FocusPlan {
                set_input_focus: 0,
                take_focus: false,
                set_active: true,
            })
        );

        // Passive (WM_HINTS.input = true or omitted, no WM_TAKE_FOCUS).
        assert_eq!(
            focus_plan(0, 10, Some(&win(None, false)), false),
            Some(FocusPlan {
                set_input_focus: 10,
                take_focus: false,
                set_active: true,
            })
        );

        // Locally Active (WM_HINTS.input = true, WM_TAKE_FOCUS).
        assert_eq!(
            focus_plan(0, 10, Some(&win(Some(true), true)), false),
            Some(FocusPlan {
                set_input_focus: 10,
                take_focus: true,
                set_active: true,
            })
        );

        // Globally Active (Wine: WM_HINTS.input = false, WM_TAKE_FOCUS).
        assert_eq!(
            focus_plan(9, 10, Some(&win(Some(false), true)), false),
            Some(FocusPlan {
                set_input_focus: 0,
                take_focus: true,
                set_active: true,
            })
        );

        // No Input (WM_HINTS.input = false, no WM_TAKE_FOCUS).
        assert_eq!(
            focus_plan(9, 10, Some(&win(Some(false), false)), false),
            Some(FocusPlan {
                set_input_focus: 0,
                take_focus: false,
                set_active: true,
            })
        );
    }

    #[test]
    fn focus_plan_reapplies_when_late_protocols_or_hints_arrive() {
        // Wine window already focused before WM_HINTS/WM_PROTOCOLS replies arrived.
        assert_eq!(
            focus_plan(10, 10, Some(&win(Some(false), true)), true),
            Some(FocusPlan {
                set_input_focus: 0,
                take_focus: true,
                set_active: false,
            })
        );

        // A late no-input model cannot leave the old core focus behind.
        assert_eq!(
            focus_plan(10, 10, Some(&win(Some(false), false)), true),
            Some(FocusPlan {
                set_input_focus: 0,
                take_focus: false,
                set_active: false,
            })
        );

        // Locally Active window already focused when WM_PROTOCOLS arrives late.
        assert_eq!(
            focus_plan(10, 10, Some(&win(Some(true), true)), true),
            Some(FocusPlan {
                set_input_focus: 10,
                take_focus: true,
                set_active: false,
            })
        );
    }
}
