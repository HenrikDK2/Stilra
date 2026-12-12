use super::configure::valid_configure_mask;
use super::*;
use stilra_x11::PropertyRange;

impl Manager {
    /// Select CLIPBOARD owner changes and ask who owns it now: a client may have taken it
    /// before the events were selected.
    pub(super) fn watch_clipboard(&mut self, ext: stilra_x11::Extension) -> io::Result<()> {
        self.conn.extension_version(ext, 5, 0)?;
        let clipboard = self.atoms.as_ref().unwrap().clipboard;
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

        if owner != self.owner {
            if owner != 0 || host.has_x_text() {
                host.set_x_text(None);
            }

            if owner != 0 {
                self.conn
                    .convert_selection(self.owner, a.clipboard, a.utf8, a.transfer, time)?;
            }
        }

        Ok(())
    }

    #[expect(
        clippy::too_many_lines,
        clippy::cognitive_complexity,
        reason = "quality backlog: X11 dispatch"
    )]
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
                // An owner found by query has no change time; take the one its answer echoes.
                self.selection.timestamp = time;
                let seq = self.conn.get_property(
                    self.owner,
                    property,
                    a.utf8,
                    PropertyRange::new(0, (crate::selection::LIMIT / 4) as u32),
                    true,
                )?;
                self.replies
                    .insert(seq, Reply::Text(self.selection.remote, time));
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
                let w = self.windows.entry(window).or_default();
                w.override_redirect = override_redirect;
                w.requested = Rect::new(g.x.into(), g.y.into(), g.width.into(), g.height.into());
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
            } => {
                let w = self.windows.entry(window).or_default();
                host.x().windows_changed = true;
                w.override_redirect = true;

                if w.parent.is_none() && self.focused != 0 {
                    w.parent = Some(self.focused);
                }
            }
            // Never touch the root or our own windows, whatever the event claims.
            Event::MapRequest { window, .. }
                if [self.root, self.owner, self.settings.owner].contains(&window) => {}
            Event::MapRequest { window, .. } => {
                host.trace("x_map_request", window.into());
                self.windows.entry(window).or_default();
                // PropertyChange and FocusChange: client-assigned child focus can arrive late.
                self.conn.select_input(window, (1 << 22) | (1 << 21))?;

                for atom in a.window_properties() {
                    self.replies.insert(
                        a.read(&mut self.conn, window, atom)?,
                        Reply::Property(window, atom),
                    );
                }

                self.conn.map_window(window)?;
            }
            Event::Focus { window, entered } if window == self.focused => {
                // A notification is only a wakeup, not proof of actual core focus.
                self.focus_event(entered, host)?;
            }
            Event::Property {
                window,
                atom,
                time,
                deleted: false,
            } if window == self.owner && atom == a.check => {
                self.note_focus_clock(time);
            }
            Event::Property {
                window,
                atom,
                time,
                deleted: false,
            } if window == self.settings.owner && atom == a.xsettings => {
                self.claim_settings(time)?;
            }
            Event::SelectionClear {
                owner, selection, ..
            } if owner == self.settings.owner && selection == a.xsettings_selection => {
                self.close_settings()?;
            }

            Event::Property { window, atom, .. }
                if self.windows.contains_key(&window) && a.window_properties().contains(&atom) =>
            {
                self.replies.insert(
                    a.read(&mut self.conn, window, atom)?,
                    Reply::Property(window, atom),
                );
            }

            Event::ConfigureRequest {
                window,
                mask,
                geometry: g,
                sibling,
                stack_mode,
                ..
            } => {
                if let Some(rect) = self.windows.get(&window).and_then(|w| {
                    w.rect
                        .filter(|_| !w.override_redirect && w.parent.is_none() && !w.dialog)
                }) {
                    // ICCCM requires a synthetic ConfigureNotify when a tiled request is denied.
                    let mut notify = [0; 32];
                    notify[0] = 22;
                    notify[4..8].copy_from_slice(&window.to_le_bytes());
                    notify[8..12].copy_from_slice(&window.to_le_bytes());

                    for (dst, value) in notify[16..24]
                        .as_chunks_mut::<2>()
                        .0
                        .iter_mut()
                        .zip([rect.x, rect.y, rect.w, rect.h])
                    {
                        dst.copy_from_slice(&(value as u16).to_le_bytes());
                    }

                    self.conn.send_event(window, 1 << 17, &notify)?;
                    return Ok(());
                }
                let v = [
                    g.x as u32,
                    g.y as u32,
                    g.width.into(),
                    g.height.into(),
                    g.border.into(),
                    sibling,
                    stack_mode.into(),
                ];
                let mask = valid_configure_mask(mask, g.width, g.height, stack_mode);
                let mut values = [0; 7];
                let mut count = 0;

                for (i, value) in v.into_iter().enumerate() {
                    if mask & (1 << i) != 0 {
                        values[count] = value;
                        count += 1;
                    }
                }

                self.conn.configure_window(window, mask, &values[..count])?;

                if let Some(w) = self.windows.get_mut(&window) {
                    if mask & 1 != 0 {
                        w.requested.x = g.x.into();
                    }

                    if mask & 2 != 0 {
                        w.requested.y = g.y.into();
                    }

                    if mask & 4 != 0 {
                        w.requested.w = g.width.into();
                    }

                    if mask & 8 != 0 {
                        w.requested.h = g.height.into();
                    }

                    w.rect = None;
                    host.x().windows_changed = true;
                }
            }
            Event::Unmap { window, .. } | Event::Destroy { window, .. } => {
                if matches!(event, Event::Destroy { .. }) {
                    self.windows.remove(&window);
                } else if let Some(w) = self.windows.get_mut(&window) {
                    w.serial = None;
                    w.legacy = None;
                    w.rect = None;

                    if w.iconic.take().is_some() {
                        self.conn.delete_property(window, a.wm_state)?;
                    }
                }

                host.window_gone(window, matches!(event, Event::Unmap { .. }));
            }
            Event::ClientMessage {
                window,
                kind,
                format: 32,
                data,
            } => {
                if host.visibility_request(a, window, kind, event) {
                    return Ok(());
                }

                if let Some(w) = self.windows.get_mut(&window) {
                    if (kind == a.moveresize || kind == a.state)
                        && let Some(id) = host.tiled_surface(window)
                    {
                        if kind == a.moveresize {
                            host.move_resize(id, data[2], data[3]);
                            return Ok(());
                        }

                        if kind == a.state
                            && data[1..3].contains(&a.max_horz)
                            && data[1..3].contains(&a.max_vert)
                        {
                            let on = match data[0] {
                                0 => false,
                                1 => true,
                                2 => host.floating(id),
                                _ => return Ok(()),
                            };

                            // Force publication for the first explicit request,
                            // even if already tiled.
                            w.maximized.get_or_insert(!on);
                            host.set_floating(id, !on);
                            host.x().windows_changed = true;
                        }
                    }

                    if let Some((_, serial)) = a.surface_serial_message(event) {
                        w.serial = Some(serial);
                        host.x().windows_changed = true;
                    }

                    if let Some((_, id)) = a.surface_id(event) {
                        w.legacy = Some(id);
                        host.x().windows_changed = true;
                    }

                    let fullscreen = w.requested_full.unwrap_or(w.fullscreen);

                    if let Some((_, on)) = a.state_request(event, a.fullscreen, fullscreen) {
                        w.requested_full = Some(on);
                        host.x().windows_changed = true;
                    }
                }
            }
            _ => {}
        }

        Ok(())
    }
}
