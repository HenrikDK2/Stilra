use super::*;
impl Manager {
    pub fn sync(&mut self, s: &mut State, poll: &Poll) -> io::Result<()> {
        self.publish_dpi(s)?;

        let Some(a) = &self.atoms else {
            return self.flush(poll);
        };

        self.selection.writes(s, poll);

        if std::mem::take(&mut s.clipboard.native_changed) {
            let native = s.clipboard.native_text().is_some();

            if native || self.selection.remote == self.owner {
                self.selection.remote = if native { self.owner } else { 0 };
                self.conn.set_selection_owner(
                    if native { self.owner } else { 0 },
                    a.clipboard,
                    0,
                )?;
            }
        }

        let focus = if s.xwindows_changed {
            let focus = self.reconcile(s)?;
            s.foreign.changed();
            s.xwindows_changed = false;
            focus
        } else {
            self.focused
        };
        let a = self.atoms.as_ref().unwrap();

        for key in s.xevents.drain(..) {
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

        if focus != self.focused {
            self.focused = focus;
            self.conn.set_input_focus(
                if focus == 0
                    || self
                        .windows
                        .get(&focus)
                        .is_some_and(|w| w.accepts_focus == Some(false))
                {
                    1
                } else {
                    focus
                },
                0,
            )?;

            if self.windows.get(&focus).is_some_and(|w| w.take_focus) {
                a.take_focus(&mut self.conn, focus, 0)?;
            }

            a.set_active(&mut self.conn, self.root, focus)?;
        }

        if s.xfocus.window == Some(focus) && self.focus_reply.is_none_or(|(_, w)| w != focus) {
            let seq = self.conn.get_input_focus()?;
            self.focus_reply = Some((seq, focus));
            self.replies.insert(seq, Reply::Focus(focus));
        }

        for id in s.xclose.drain(..) {
            let Some(w) = self.windows.get(&id) else {
                continue;
            };

            if w.delete {
                a.delete_window(&mut self.conn, id, 0)?;
            } else {
                self.conn.kill_client(id)?;
            }
        }

        self.flush(poll)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "quality backlog: extract named steps"
    )]
    fn reconcile(&mut self, s: &mut State) -> io::Result<u32> {
        let a = self.atoms.as_ref().unwrap();
        let mut mapped = false;
        let bounds = s.bounds();

        for surf in &mut s.surfaces {
            if surf.xwindow.is_none()
                && surf.xclient.as_ref() == Some(&self.peer)
                && let Some((&id, w)) = self.windows.iter_mut().find(|(_, w)| {
                    (w.serial.is_some() && w.serial == surf.xserial)
                        || w.legacy == Some(surf.obj.id().protocol_id())
                })
            {
                surf.xwindow = Some(id);
                w.titles.current().clone_into(&mut surf.title);
                surf.app_id = std::str::from_utf8(&w.class)
                    .ok()
                    .filter(|id| !id.is_empty())
                    .map(str::to_owned);
                surf.xowner = id & !self.conn.setup().unwrap().resource_mask;
                surf.xoverride = w.override_redirect;
                surf.xfloating = w.override_redirect || w.parent.is_some() || w.dialog;
                w.class_changed = true;
                s.xevents.reserve(16);
                s.xfocus.reserve();

                if surf.mapped && !surf.xfloating {
                    surf.map_window(&mut s.model, &s.apps, bounds, &mut s.trace);
                    mapped = true;
                }

                if surf.mapped && !surf.xoverride {
                    s.trace
                        .push(crate::trace::Event::Number("map", surf.id.into()));
                    mapped = true;
                }
            }

            if surf.mapped
                && let Some(w) = surf.xwindow.and_then(|id| self.windows.get_mut(&id))
                && let Some(on) = w.requested_full.take()
            {
                s.model.set_fullscreen(surf.id, on);
                mapped = true;
            }
        }

        if mapped {
            s.arrange();
        }

        let mut transient_focus = None;

        for i in 0..s.surfaces.len() {
            if !s.surfaces[i].mapped {
                continue;
            }

            let Some(w) = s.surfaces[i].xwindow.and_then(|id| self.windows.get(&id)) else {
                continue;
            };

            let parent = w
                .parent
                .and_then(|id| s.surfaces.iter().find(|p| p.xwindow == Some(id)));
            let parent_id = parent.map(|surface| surface.id);

            if !s.surfaces[i].xfloating {
                s.surfaces[i].parent_id = parent_id;
                continue;
            }

            let base = match parent {
                Some(p) => p.rect,
                None => Some(s.bounds()),
            };

            // X root units: output pixels at native scale, logical units otherwise.
            let xscale = s.xscale();
            let requested = w.requested;
            let (left, top, width, height) =
                xscale.rect_to_physical((requested.x, requested.y, requested.w, requested.h));
            let requested = Rect::new(left, top, width, height);

            let r = base.map(|p| {
                if w.override_redirect {
                    requested
                } else {
                    // Client-drawn shadow lies outside the window: the tile hugs the rest.
                    let [left, right, top, bottom] = w.extents.unwrap_or_default();
                    let shadow_w = xscale.to_physical(left + right);
                    let shadow_h = xscale.to_physical(top + bottom);
                    let width = (requested.w - shadow_w).clamp(1, p.w.max(1));
                    let height = (requested.h - shadow_h).clamp(1, p.h.max(1));
                    Rect::new(
                        p.x + (p.w - width) / 2,
                        p.y + (p.h - height) / 2,
                        width,
                        height,
                    )
                }
            });

            if !w.override_redirect
                && r.is_some()
                && parent.is_none_or(|p| Some(p.id) == s.model.current())
            {
                transient_focus = Some(s.surfaces[i].id);
            }

            let surf = &mut s.surfaces[i];
            surf.parent_id = parent_id;

            if r != surf.rect {
                if let Some(old) = surf.rect {
                    s.dirty.add(old);
                }

                if let Some(new) = r {
                    s.dirty.add(new);
                }

                surf.rect = r;
                surf.border = false;
            }
        }

        if transient_focus.is_some() {
            s.change_focus(transient_focus);
        }

        let mut focus = 0;
        let xscale = s.xscale();

        for surf in &mut s.surfaces {
            let Some(id) = surf.xwindow else { continue };
            let Some(w) = self.windows.get_mut(&id) else {
                continue;
            };

            if std::mem::take(&mut w.urgent_changed) {
                let focused = s.focused.as_ref() == Some(&surf.obj);

                s.activation.set_urgent(surf.id, w.urgent && !focused);
                s.panel.dirty = true;
            }

            apply_extents(w, surf, s.scale, &mut s.dirty);

            if std::mem::take(&mut w.class_changed) {
                s.panel.dirty = true;
                surf.app_id = std::str::from_utf8(&w.class).ok().map(str::to_owned);
                surf.settings = s.window.resolve(&s.apps, surf.app_id.as_deref());
                surf.resolve_outline(s.outline, &s.apps);
                surf.pass_combos.clear();

                if s.xkeys == crate::xwayland::Keys::Rules
                    && let Ok(class) = std::str::from_utf8(&w.class)
                {
                    surf.pass_combos.extend(
                        s.keys
                            .pass
                            .iter()
                            .filter(|r| r.matches(class))
                            .map(|r| r.combo),
                    );
                    surf.pass_combos.sort_unstable();
                    surf.pass_combos.dedup();
                }
            }

            if Some(&surf.obj) == s.focused.as_ref() {
                focus = id;
            }

            configure_managed(&mut self.conn, id, w, surf, xscale)?;

            let full = s.model.fullscreen(surf.id);
            let maximized = !s.model.floating(surf.id);
            let max_changed = w.maximized.is_some_and(|last| last != maximized);

            if full != w.fullscreen || max_changed {
                if w.maximized.is_some() {
                    w.maximized = Some(maximized);
                    w.states
                        .retain(|&atom| atom != a.max_horz && atom != a.max_vert);
                    if maximized {
                        w.states.extend([a.max_horz, a.max_vert]);
                    }
                }

                w.fullscreen = full;
                a.set_fullscreen(&mut self.conn, id, &w.states, full, &mut self.scratch)?;
            }
        }

        s.resolve_effects();

        Ok(focus)
    }
}

fn configure_managed(
    conn: &mut Connection,
    id: u32,
    window: &mut Window,
    surface: &crate::state::Surface,
    scale: crate::scale::Scale,
) -> io::Result<()> {
    if window.override_redirect || surface.rect.is_none() {
        return Ok(());
    }

    let content = surface.content();
    let (left, top, width, height) =
        scale.rect_to_logical((content.x, content.y, content.w, content.h));
    let [shadow_left, shadow_right, shadow_top, shadow_bottom] = window.extents.unwrap_or_default();
    let rect = Rect::new(
        left - shadow_left,
        top - shadow_top,
        (width + shadow_left + shadow_right).max(1),
        (height + shadow_top + shadow_bottom).max(1),
    );

    // Keep the cache in X units for synthetic ConfigureNotify and scale reloads.
    if window.rect != Some(rect) {
        conn.configure_window(
            id,
            31,
            &[
                rect.x as u32,
                rect.y as u32,
                rect.w as u32,
                rect.h as u32,
                0,
            ],
        )?;
        window.rect = Some(rect);
    }

    Ok(())
}

/// Copies a changed `_GTK_FRAME_EXTENTS` to the surface so its window
/// geometry (border, hit test, layout) excludes the client-drawn shadow, and
/// forces the X window to be configured again with the margins added.
fn apply_extents(
    window: &mut Window,
    surface: &mut crate::state::Surface,
    output: crate::scale::Scale,
    dirty: &mut crate::render::Damage,
) {
    if !std::mem::take(&mut window.extents_changed) {
        return;
    }

    surface.xextents = window.extents;
    window.rect = None;

    if surface.refresh_geometry(output)
        && let Some(rect) = surface.rect
    {
        dirty.add(rect);
    }
}
