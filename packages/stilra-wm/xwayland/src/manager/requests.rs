//! Window requests from X clients: configure, unmap/destroy and client messages.
use super::configure::valid_configure_mask;
use super::*;

impl Manager {
    pub(super) fn configure_request(
        &mut self,
        event: Event,
        host: &mut impl XwmHost,
    ) -> io::Result<()> {
        let Event::ConfigureRequest {
            window,
            mask,
            geometry: g,
            sibling,
            stack_mode,
            ..
        } = event
        else {
            return Ok(());
        };
        if let Some(rect) = self.windows.get(&window).and_then(|w| {
            w.rect.filter(|_| {
                !w.override_redirect
                    && (w.fullscreen
                        || !w.prefers_float()
                        || host
                            .tiled_surface(window)
                            .is_some_and(|id| !host.floating(id)))
            })
        }) {
            self.notify_configure_denied(window, rect)?;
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

        Ok(())
    }

    pub(super) fn window_gone(&mut self, event: Event, host: &mut impl XwmHost) -> io::Result<()> {
        let (Event::Unmap { window, .. } | Event::Destroy { window, .. }) = event else {
            return Ok(());
        };
        let a = self.atoms.as_ref().unwrap();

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

        Ok(())
    }

    pub(super) fn client_message(
        &mut self,
        event: Event,
        host: &mut impl XwmHost,
    ) -> io::Result<()> {
        let Event::ClientMessage {
            window, kind, data, ..
        } = event
        else {
            return Ok(());
        };
        let a = self.atoms.as_ref().unwrap();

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

        Ok(())
    }
}
