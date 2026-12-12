use super::window_state::configure_managed;
use super::*;
use crate::Reconcile;

impl Manager {
    pub fn sync(&mut self, host: &mut impl XwmHost, poll: &Poll) -> io::Result<()> {
        self.publish_settings(host)?;

        let Some(a) = &self.atoms else {
            return self.flush(poll);
        };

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
        let a = self.atoms.as_ref().unwrap();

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

        let dirty = host.x().focus.take_dirty(focus);
        let time = host.x().focus.time();

        if let Some(plan) = focus_plan(self.focused, focus, self.windows.get(&focus), dirty) {
            self.focused = focus;

            if let Some(target) = plan.set_input_focus {
                self.conn.set_input_focus(target, time)?;
            }

            if plan.take_focus {
                a.take_focus(&mut self.conn, focus, time)?;
            }

            if plan.set_active {
                a.set_active(&mut self.conn, self.root, focus)?;
            }
        }

        if host.x().focus.window == Some(focus) && self.focus_reply.is_none_or(|(_, w)| w != focus)
        {
            let seq = self.conn.get_input_focus()?;
            self.focus_reply = Some((seq, focus));
            self.replies.insert(seq, Reply::Focus(focus));
        }

        for id in host.x().close.drain(..) {
            let Some(w) = self.windows.get(&id) else {
                continue;
            };

            if w.delete {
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
        let resource_mask = self.conn.setup().unwrap().resource_mask;
        let placement = host.reconcile(Reconcile {
            windows: &mut self.windows,
            peer: &self.peer,
            resource_mask,
        });
        let a = self.atoms.as_ref().unwrap();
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
struct FocusPlan {
    set_input_focus: Option<u32>,
    take_focus: bool,
    set_active: bool,
}

fn focus_plan(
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
            set_input_focus: Some(0),
            take_focus: false,
            set_active: true,
        });
    }

    let accepts = window.is_none_or(|w| w.accepts_focus != Some(false));
    let take_focus = window.is_some_and(|w| w.take_focus);

    let set_input_focus = if accepts {
        Some(focus)
    } else if changed {
        Some(0)
    } else {
        None
    };

    Some(FocusPlan {
        set_input_focus,
        take_focus,
        set_active: changed,
    })
}

#[cfg(test)]
mod tests {
    use super::{FocusPlan, Window, focus_plan};

    fn win(accepts_focus: Option<bool>, take_focus: bool) -> Window {
        Window {
            accepts_focus,
            take_focus,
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
                set_input_focus: Some(0),
                take_focus: false,
                set_active: true,
            })
        );

        // Passive (WM_HINTS.input = true or omitted, no WM_TAKE_FOCUS).
        assert_eq!(
            focus_plan(0, 10, Some(&win(None, false)), false),
            Some(FocusPlan {
                set_input_focus: Some(10),
                take_focus: false,
                set_active: true,
            })
        );

        // Locally Active (WM_HINTS.input = true, WM_TAKE_FOCUS).
        assert_eq!(
            focus_plan(0, 10, Some(&win(Some(true), true)), false),
            Some(FocusPlan {
                set_input_focus: Some(10),
                take_focus: true,
                set_active: true,
            })
        );

        // Globally Active (Wine: WM_HINTS.input = false, WM_TAKE_FOCUS).
        assert_eq!(
            focus_plan(9, 10, Some(&win(Some(false), true)), false),
            Some(FocusPlan {
                set_input_focus: Some(0),
                take_focus: true,
                set_active: true,
            })
        );

        // No Input (WM_HINTS.input = false, no WM_TAKE_FOCUS).
        assert_eq!(
            focus_plan(9, 10, Some(&win(Some(false), false)), false),
            Some(FocusPlan {
                set_input_focus: Some(0),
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
                set_input_focus: None,
                take_focus: true,
                set_active: false,
            })
        );

        // Locally Active window already focused when WM_PROTOCOLS arrives late.
        assert_eq!(
            focus_plan(10, 10, Some(&win(Some(true), true)), true),
            Some(FocusPlan {
                set_input_focus: Some(10),
                take_focus: true,
                set_active: false,
            })
        );
    }
}
