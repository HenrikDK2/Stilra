use super::*;
use crate::selection::Parts;
use stilra_x11::PropertyRange;

/// Text from the X11 owner arrived whole, as a `part`, or as the announcement of parts: then
/// deleting the announcement, for which this returns true, asks for the first one.
pub(super) fn clipboard_text(
    parts: &mut Parts,
    atoms: &Atoms,
    host: &mut impl XwmHost,
    property: &stilra_x11::Property<'_>,
    part: bool,
) -> bool {
    let text = property.kind == atoms.utf8 && property.format == 8 && property.remaining == 0;

    if part && !text {
        parts.abandon();
    } else if part {
        if let Some(whole) = parts.receive(property.data) {
            host.set_x_text(Some(whole.into()));
        }
    } else if text {
        host.set_x_text(Some(property.data.into()));
    } else if property.kind == atoms.incr {
        parts.expect();
        return true;
    }

    false
}

impl Manager {
    /// Select CLIPBOARD owner changes and ask who owns it now: a client may have taken it
    /// before the events were selected.
    pub(super) fn watch_clipboard(&mut self, ext: stilra_x11::Extension) -> io::Result<()> {
        self.conn.extension_version(ext, 5, 0)?;
        let clipboard = interned(&self.atoms).clipboard;
        self.conn
            .xfixes_select_selection_input(ext, self.owner, clipboard, 7)?;
        let query = self.conn.get_selection_owner(clipboard)?;
        self.replies.insert(query, Reply::ClipboardOwner);

        Ok(())
    }

    /// Answer to the startup owner query; a later change event wins over it.
    pub(super) fn found_clipboard_owner(
        &mut self,
        owner: u32,
        host: &mut impl XwmHost,
    ) -> io::Result<()> {
        if owner != 0 && self.selection.remote == 0 {
            self.clipboard_owner(owner, 0, host)?;
        }

        Ok(())
    }

    /// The CLIPBOARD owner changed (or was found at startup): drop the old X text and
    /// ask a new foreign owner for its UTF-8 text.
    pub(super) fn clipboard_owner(
        &mut self,
        owner: u32,
        time: u32,
        host: &mut impl XwmHost,
    ) -> io::Result<()> {
        let Some(a) = &self.atoms else { return Ok(()) };
        self.selection.remote = owner;
        self.selection.timestamp = time;
        self.selection.parts.abandon();

        if owner == 0 {
            // The owner exited or gave it up, whichever window has the focus.
            host.clear_x_text();
        } else if owner != self.owner {
            host.set_x_text(None);
            self.conn
                .convert_selection(self.owner, a.clipboard, a.utf8, a.transfer, time)?;
        }

        Ok(())
    }

    pub(super) fn event(
        &mut self,
        event: Event,
        host: &mut impl XwmHost,
        poll: &Poll,
    ) -> io::Result<()> {
        let Some(a) = &self.atoms else { return Ok(()) };

        crate::keys::note_event_time(&mut host.x().focus, event);

        match event {
            Event::SelectionOwner {
                selection,
                owner,
                selection_time,
                ..
            } if selection == a.clipboard => self.clipboard_owner(owner, selection_time, host)?,
            Event::SelectionNotify {
                requestor,
                selection,
                target,
                property,
                time,
            } if requestor == self.owner
                && selection == a.clipboard
                && property == a.transfer
                && target == a.utf8
                && (time == self.selection.timestamp || self.selection.timestamp == 0) =>
            {
                self.read_clipboard_text(property, time)?;
            }

            Event::SelectionRequest {
                owner, selection, ..
            } if owner == self.owner && selection == a.clipboard => {
                self.selection
                    .request(&mut self.conn, a, event, host, poll)?;
            }
            Event::Create {
                window,
                parent,
                geometry: g,
                override_redirect,
            } if parent == self.root && window != self.owner && window != self.settings.owner => {
                if let Some(w) = self.window_entry(window) {
                    w.override_redirect = override_redirect;
                    w.requested =
                        Rect::new(g.x.into(), g.y.into(), g.width.into(), g.height.into());
                }
            }
            Event::Configure {
                override_redirect: true,
                window,
                geometry: g,
                ..
            } => {
                if let Some(w) = self.windows.get_mut(&window) {
                    host.x().windows_changed = true;
                    w.requested =
                        Rect::new(g.x.into(), g.y.into(), g.width.into(), g.height.into());
                }
            }
            Event::Map {
                window,
                override_redirect: true,
                ..
            } => self.map_override_redirect(window, host),
            // Never touch the root or our own windows, whatever the event claims.
            Event::MapRequest { window, .. }
                if [self.root, self.owner, self.settings.owner].contains(&window) => {}
            Event::MapRequest { window, .. } => self.map_request(window, host)?,
            Event::Focus { window, entered } if window == self.focused => {
                // A notification is only a wakeup, not proof of actual core focus.
                self.focus_event(entered, host)?;
            }
            Event::Property {
                window,
                atom,
                time,
                deleted,
            } => self.property_event(window, atom, time, deleted)?,
            Event::SelectionClear {
                owner, selection, ..
            } if owner == self.settings.owner && selection == a.xsettings_selection => {
                self.close_settings()?;
            }

            Event::ConfigureRequest { .. } => self.configure_request(event, host)?,
            Event::Unmap { .. } | Event::Destroy { .. } => self.window_gone(event, host)?,
            Event::ClientMessage { format: 32, .. } => self.client_message(event, host)?,
            Event::Unknown(code) => self.outputs_changed(code)?,
            _ => {}
        }

        Ok(())
    }

    fn property_event(
        &mut self,
        window: u32,
        atom: u32,
        time: u32,
        deleted: bool,
    ) -> io::Result<()> {
        let a = interned(&self.atoms);
        if !deleted && window == self.owner && atom == a.check {
            self.note_focus_clock(time);
        } else if !deleted && window == self.settings.owner && atom == a.xsettings {
            self.claim_settings(time)?;
        } else if !deleted && window == self.owner && atom == a.transfer {
            if self.selection.parts.expecting() {
                self.read_transfer(atom, Reply::TextPart)?;
            }
        } else if deleted {
            let now = stilra_sys::time::monotonic_ns();
            self.selection
                .parts
                .deleted(&mut self.conn, window, atom, now)?;
            self.read_window_property(window, atom)?;
        } else {
            self.read_window_property(window, atom)?;
        }
        Ok(())
    }

    fn read_window_property(&mut self, window: u32, atom: u32) -> io::Result<()> {
        let a = interned(&self.atoms);
        if self.windows.contains_key(&window)
            && a.window_properties().contains(&atom)
            && self.can_track_reply()
        {
            let seq = a.read(&mut self.conn, window, atom)?;
            self.replies.insert(seq, Reply::Property(window, atom));
        }
        Ok(())
    }

    /// Asks for the clipboard text the owner converted into our transfer property.
    fn read_clipboard_text(&mut self, property: u32, time: u32) -> io::Result<()> {
        // An owner found by query has no change time; take the one its answer echoes.
        self.selection.timestamp = time;
        self.read_transfer(property, Reply::Text)
    }

    /// Reads and deletes `property` of our own window; `reply` tells what it holds.
    fn read_transfer(
        &mut self,
        property: u32,
        reply: impl FnOnce(u32, u32) -> Reply,
    ) -> io::Result<()> {
        if !self.can_track_reply() {
            self.selection.parts.abandon();
            return Ok(());
        }
        let utf8 = interned(&self.atoms).utf8;
        let whole = PropertyRange::new(0, (crate::selection::MAX_TEXT / 4) as u32);
        let seq = self
            .conn
            .get_property(self.owner, property, utf8, whole, true)?;
        let tag = reply(self.selection.remote, self.selection.timestamp);
        self.replies.insert(seq, tag);

        Ok(())
    }

    /// An unmanaged popup mapped itself; it hangs off the focused window.
    fn map_override_redirect(&mut self, window: u32, host: &mut impl XwmHost) {
        let focused = self.focused;
        let Some(w) = self.window_entry(window) else {
            return;
        };
        host.x().windows_changed = true;
        w.override_redirect = true;

        if w.parent.is_none() && focused != 0 {
            w.parent = Some(focused);
        }
    }

    fn map_request(&mut self, window: u32, host: &mut impl XwmHost) -> io::Result<()> {
        host.trace("x_map_request", window.into());
        if self.window_entry(window).is_none() {
            return Ok(());
        }
        let a = interned(&self.atoms);
        self.conn.select_input(window, crate::WINDOW_EVENTS)?;

        for atom in a.window_properties() {
            if !self.can_track_reply() {
                break;
            }
            self.replies.insert(
                a.read(&mut self.conn, window, atom)?,
                Reply::Property(window, atom),
            );
        }

        self.conn.map_window(window)?;

        Ok(())
    }
}
