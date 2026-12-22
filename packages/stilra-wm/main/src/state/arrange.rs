use super::*;

fn damage_arrangement(
    dirty: &mut Damage,
    surface: &mut Surface,
    rect: Option<Rect>,
    border: bool,
    active: bool,
    floating: bool,
) {
    let tiled_outline = border && !floating;

    if rect != surface.rect
        || surface.decoration.border != border
        || surface.decoration.tiled_outline != tiled_outline
    {
        for area in [surface.rect, rect].into_iter().flatten() {
            dirty.window(surface, area, area);
        }
    } else if active != surface.active
        && border
        && let Some(area) = rect
    {
        // Handle mode keeps both outlines transparent across activation.
        // Style transitions separately invalidate each retargeted mark.
        crate::render::outline::Outline::for_surface(surface, area)
            .damage_mark(dirty, surface.decoration.indicator.handle);
    }

    surface.decoration.tiled_outline = tiled_outline;
}

impl State {
    /// Places layer surfaces and picks who should hold keyboard focus: the lock
    /// surface while locked, else an exclusive layer surface, else the current window.
    fn keyboard_target(&mut self, current: Option<u32>) -> Option<u32> {
        let layer_focus = self.arrange_layers();

        if self.session.lock.locked() {
            self.lock_surface_id()
        } else {
            layer_focus.or(current)
        }
    }

    /// `mapped_layer` is `Some(exclusive_keyboard)` when a layer surface just
    /// mapped. An exclusive one ends popup grabs so the first press reaches it.
    pub(super) fn arrange_after_commit(&mut self, mapped_layer: Option<bool>) {
        if mapped_layer == Some(true) {
            self.release_popup_grabs();
        }

        self.arrange();

        if let Some(exclusive) = mapped_layer {
            self.layer_pointer_mapped(exclusive);
        }
    }

    pub fn arrange(&mut self) {
        self.arrange_windows(None);
    }

    /// Size and role changes are not activation requests. A focused X11
    /// transient lives outside the desktop model, but still owns the keyboard.
    pub(crate) fn arrange_after_hint(&mut self) {
        let transient = self
            .surfaces
            .iter()
            .find(|s| {
                s.x.floating
                    && !s.x.override_redirect
                    && s.mapped
                    && !s.x.transient_minimized
                    && s.rect.is_some()
                    && Some(&s.obj) == self.focused.as_ref()
            })
            .map(|s| s.id);
        self.arrange_windows(transient);
    }

    fn prepare_arrange_scratch(&self, scratch: &mut parents::ArrangeScratch) {
        self.model
            .collect_arranged(&mut scratch.shown, &mut scratch.minimized);
        scratch.full_by_monitor.clear();
        for (monitor, output) in self.outputs.iter().enumerate() {
            let full = self
                .model
                .current_on(monitor)
                .filter(|&id| self.model.fullscreen(id))
                .map(|id| (id, output.canvas));
            scratch.full_by_monitor.push(full);
        }
    }

    /// Lightweight focus-only update when hover-focus switches between two
    /// mapped non-floating, non-fullscreen windows whose geometry did not
    /// change. Avoids full `arrange_windows()`, layer re-layout, XWayland sync
    /// for native Wayland windows, and unrelated-surface dirtying.
    /// Returns `false` if a full `arrange()` is required.
    pub(crate) fn arrange_focus_only(&mut self, old: Option<u32>, new: u32) -> bool {
        if self.session.lock.locked()
            || self.drag.is_some()
            || self.render.anim.overview.visible()
            || self.model.floating(new)
            || old.is_some_and(|id| self.model.floating(id))
            || self.model.fullscreen(new)
            || old.is_some_and(|id| self.model.fullscreen(id))
            || self.focus_locked()
        {
            return false;
        }

        let new_ready = self.surfaces.iter().any(|s| {
            s.id == new
                && s.mapped
                && s.rect.is_some()
                && s.layer_shell.role.is_none()
                && !s.x.floating
                && s.popups.xdg.is_none()
        });
        if !new_ready {
            return false;
        }

        // PERF: lightweight focus-only update skips full arrange_windows() /
        // layer layout / subsurface repositioning / unrelated-surface dirtying.
        let marks = self.indicator_marks(Some(new));
        let change = self
            .render
            .anim
            .layout_change(self.model.active_workspace(), false);
        let mut x_touched = false;

        for s in &mut self.surfaces {
            if s.layer_shell.role.is_some()
                || s.popups.xdg.is_some()
                || s.sub.is_some()
                || s.drag.role
                || s.x.floating
            {
                continue;
            }
            let active = s.id == new;
            let was_active = s.active;
            let marked_changed = s.decoration.indicator.marked != marks.0;
            if active == was_active && !marked_changed {
                continue;
            }
            if s.x.window.is_some() && (active || was_active) {
                x_touched = true;
            }
            s.decoration.indicator.handle = marks.1;
            damage_arrangement(
                &mut self.dirty,
                s,
                s.rect,
                s.decoration.border,
                active,
                false,
            );
            if self
                .render
                .anim
                .focus(s, (active, marks.0), &change, &mut self.dirty)
            {
                self.trace.push(Event::Animation("focus", s.id, true));
            }
            s.active = active;
            if active != was_active
                && s.window.toplevel.is_some()
                && let Some((w, h, _, full)) = s.configures.next.or(s.configures.sent)
            {
                s.configures.next = Some((w, h, active, full));
            }
        }

        self.shell.foreign.changed();
        self.panel.dirty = true;
        if x_touched {
            self.x.windows_changed = true;
        }
        self.change_focus(Some(new));
        true
    }

    fn arrange_windows(&mut self, transient: Option<u32>) {
        self.invalidate_hit_cache();
        self.cancel_workspace_swipe();
        self.assign_surface_scales();
        self.shell.foreign.changed();
        self.panel.dirty = true;
        self.x.windows_changed = true;
        let current = self.model.current();
        let locked = self.session.lock.locked();
        let hold_notifications = self.notification_hold();
        let focus = self.keyboard_target(transient.or(current));
        // A layer overlay holding the keyboard leaves the current window activated.
        let activated = if locked { focus } else { current };
        let change = self
            .render
            .anim
            .layout_change(self.model.active_workspace(), self.drag.is_some());
        let mut raised = None;
        let marks = self.indicator_marks(current);
        let focused_monitor = self.model.focused_monitor();
        let mut scratch = std::mem::take(&mut self.scratch.arrange);
        self.prepare_arrange_scratch(&mut scratch);

        for s in &mut self.surfaces {
            if s.x.floating || s.drag.role || s.popups.xdg.is_some() {
                if locked && let Some(old) = s.rect.take() {
                    self.dirty.add(old);
                }

                continue;
            }

            if s.sub.is_some() || s.popups.input_method.is_some() {
                continue;
            }

            // The fullscreen window focused on this surface's monitor, and its output.
            let info = scratch.shown.get(&s.id).copied();
            let monitor = info.map_or(focused_monitor, |w| w.monitor);
            let full = scratch.full_by_monitor.get(monitor).copied().flatten();

            let covered = super::layers::under_fullscreen(&self.model, &self.outputs, s);
            let lock_output = s
                .lock
                .as_mut()
                .and_then(|lock| lock.arrange(&self.session.lock, &self.outputs, &mut self.serial));

            let rect = if !s.mapped {
                None
            } else if locked || s.lock.is_some() {
                // Locked: only lock surfaces show. Unlocked: lock surfaces are gone.
                self.render
                    .anim
                    .reveal_lock(s, lock_output, &self.style.theme);
                lock_output
            } else if s.layer_shell.role.is_some() {
                Some(s.arranged_layer_rect())
            } else if let Some((id, area)) = full {
                (s.id == id).then_some(area)
            } else {
                info.map(|w| w.rect)
            };
            let active = s.layer_shell.role.as_ref().map_or(activated, |_| focus) == Some(s.id);
            let full = full.map(|(id, _)| id);
            let border =
                (s.window.toplevel.is_some() || s.x.window.is_some()) && full != Some(s.id);
            // The configured size comes from `wanted`; the drawn tile may hug the buffer.
            let wanted = rect;
            // Client sizing and floating geometry must use the newly selected style.
            s.decoration.indicator.handle = marks.1;
            let floating = info.is_some_and(|w| w.floating);
            let rect = wanted.map(|r| s.tile(r, floating, border));
            s.configure_arranged_layer(rect, &mut self.serial);
            let rect = rect.filter(|_| !(hold_notifications && s.is_notification()));
            // Fullscreen covers the output: the top layer (panel) stays configured but hidden.
            let rect = rect.filter(|_| !covered);

            if active && !s.active && floating {
                raised = Some(s.id);
            }

            damage_arrangement(&mut self.dirty, s, rect, border, active, floating);

            if !locked
                && let Some(kind) =
                    self.render
                        .anim
                        .relayout(s, (rect, border), floating, &change, &mut self.dirty)
            {
                self.trace.push(Event::Animation(kind, s.id, true));
            }

            // Relayout needs the old border. The fade targets the new one,
            // including the first decorated frame of a newly mapped window.
            s.decoration.border = border;
            if locked {
                s.decoration.indicator.marked = marks.0;
            } else if self
                .render
                .anim
                .focus(s, (active, marks.0), &change, &mut self.dirty)
            {
                self.trace.push(Event::Animation("focus", s.id, true));
            }

            crate::profile::storage::visibility(s, rect.is_some());
            s.rect = rect;
            s.active = active;

            if let Some(wanted) = wanted {
                s.queue_arranged_toplevel(wanted, border, full == Some(s.id));
            } else if scratch.minimized.contains(&s.id) {
                s.queue_minimized_toplevel();
            }
        }

        self.scratch.arrange = scratch;
        self.finish_arrangement(raised, focus, locked);
    }

    /// Resolve child placement and focus after every root has its final tile.
    fn finish_arrangement(&mut self, raised: Option<u32>, focus: Option<u32>, locked: bool) {
        self.update_stack_roots();
        self.position_children();
        self.position_popups();
        self.damage_raised_window(raised);
        self.position_input_popups();
        self.sync_surface_outputs();
        crate::render::hdr_surface::visibility(self);
        self.resolve_effects();
        let popup = self.grabbed_popup().filter(|_| !locked);
        self.change_focus(popup.or(focus));
        self.input_lock_geometry();
        self.refresh_tile_preview();
    }

    /// A newly focused float can rise without moving. Repaint its drawn
    /// surface group, including children and popups outside the window rect.
    fn damage_raised_window(&mut self, raised: Option<u32>) {
        let Some(id) = raised else { return };

        for surface in &self.surfaces {
            if surface.order.root == Some(id)
                && let Some(rect) = surface.rect
            {
                self.dirty.add(rect);
            }
        }
    }

    /// The topmost visible popup holding a grab.
    fn grabbed_popup(&self) -> Option<u32> {
        self.surfaces
            .iter()
            .rev()
            .find(|s| {
                s.rect.is_some()
                    && s.popups
                        .xdg
                        .as_ref()
                        .is_some_and(|p| p.grabbed && !p.dismissed)
            })
            .map(|s| s.id)
    }
}

mod configure;
