use super::configure::valid_configure_mask;
use super::window_state::handle_visibility_request;
use super::*;
use stilra_x11::PropertyRange;

impl Manager {
    #[expect(
        clippy::too_many_lines,
        clippy::excessive_nesting,
        clippy::cognitive_complexity,
        reason = "quality backlog: X11 dispatch"
    )]
    pub(super) fn event(&mut self, event: Event, s: &mut State, poll: &Poll) -> io::Result<()> {
        let Some(a) = &self.atoms else { return Ok(()) };

        match event {
            Event::SelectionOwner {
                selection,
                owner,
                selection_time,
                ..
            } if selection == a.clipboard => {
                self.selection.remote = owner;
                self.selection.timestamp = selection_time;

                if owner != self.owner {
                    if owner != 0 || s.clipboard.x_text.is_some() {
                        s.set_x_text(None);
                    }

                    if owner != 0 {
                        self.conn.convert_selection(
                            self.owner,
                            selection,
                            a.utf8,
                            a.transfer,
                            selection_time,
                        )?;
                    }
                }
            }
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
                && time == self.selection.timestamp =>
            {
                let seq = self.conn.get_property(
                    self.owner,
                    property,
                    a.utf8,
                    PropertyRange::new(0, (crate::xwayland::selection::LIMIT / 4) as u32),
                    true,
                )?;
                self.replies
                    .insert(seq, Reply::Text(self.selection.remote, time));
            }

            Event::SelectionRequest {
                owner, selection, ..
            } if owner == self.owner && selection == a.clipboard => {
                self.selection.request(&mut self.conn, a, event, s, poll)?;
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
                    s.x.windows_changed = true;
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
                s.x.windows_changed = true;
                w.override_redirect = true;

                if w.parent.is_none() && self.focused != 0 {
                    w.parent = Some(self.focused);
                }
            }
            // Never touch the root or our own windows, whatever the event claims.
            Event::MapRequest { window, .. }
                if [self.root, self.owner, self.settings.owner].contains(&window) => {}
            Event::MapRequest { window, .. } => {
                s.trace
                    .push(crate::trace::Event::Number("x_map_request", window.into()));
                self.windows.entry(window).or_default();
                self.conn.select_input(window, 1 << 22)?;

                for atom in a.window_properties() {
                    self.replies.insert(
                        a.read(&mut self.conn, window, atom)?,
                        Reply::Property(window, atom),
                    );
                }

                self.conn.map_window(window)?;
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
                    s.x.windows_changed = true;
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

                if let Some(surf) = s
                    .surfaces
                    .iter_mut()
                    .find(|surf| surf.x.window == Some(window))
                {
                    for (word, bits) in std::mem::take(&mut surf.x.pressed).into_iter().enumerate()
                    {
                        let mut bits = bits;

                        while bits != 0 {
                            let key = word * 64 + bits.trailing_zeros() as usize;
                            bits &= bits - 1;

                            if matches!(event, Event::Unmap { .. }) {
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
            Event::ClientMessage {
                window,
                kind,
                format: 32,
                data,
            } => {
                if handle_visibility_request(s, a, window, kind, event) {
                    return Ok(());
                }

                if let Some(w) = self.windows.get_mut(&window) {
                    if (kind == a.moveresize || kind == a.state)
                        && let Some(id) = s
                            .surfaces
                            .iter()
                            .find(|surf| {
                                surf.x.window == Some(window) && surf.mapped && !surf.x.floating
                            })
                            .map(|surf| surf.id)
                    {
                        if kind == a.moveresize {
                            super::super::interactive::request(s, id, data[2], data[3]);
                            return Ok(());
                        }

                        if kind == a.state
                            && data[1..3].contains(&a.max_horz)
                            && data[1..3].contains(&a.max_vert)
                        {
                            let on = match data[0] {
                                0 => false,
                                1 => true,
                                2 => s.model.floating(id),
                                _ => return Ok(()),
                            };

                            // Force publication for the first explicit request, even if already tiled.
                            w.maximized.get_or_insert(!on);
                            s.set_floating(id, !on, None);
                            s.x.windows_changed = true;
                        }
                    }

                    if let Some((_, serial)) = a.surface_serial_message(event) {
                        w.serial = Some(serial);
                        s.x.windows_changed = true;
                    }

                    if let Some((_, id)) = a.surface_id(event) {
                        w.legacy = Some(id);
                        s.x.windows_changed = true;
                    }

                    let fullscreen = w.requested_full.unwrap_or(w.fullscreen);

                    if let Some((_, on)) = a.state_request(event, a.fullscreen, fullscreen) {
                        w.requested_full = Some(on);
                        s.x.windows_changed = true;
                    }
                }
            }
            _ => {}
        }

        Ok(())
    }
}
