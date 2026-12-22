use super::*;

impl Surface {
    /// Configured border color for a focus state.
    pub fn outline_color(&self, active: bool) -> [u8; 4] {
        if active && self.marked && !self.handle_style {
            self.outline.active
        } else if self.handle_style {
            // The handle marks focus; windows carry no inactive outline beside it.
            let [r, g, b, _] = self.outline.inactive;

            [r, g, b, 0]
        } else {
            self.outline.inactive
        }
    }

    /// Handle bar color for a focus state: the active color while marked, else clear.
    pub fn handle_target(&self, active: bool) -> [u8; 4] {
        let [r, g, b, a] = self.outline.active;

        if active && self.marked && self.handle_style {
            [r, g, b, a]
        } else {
            [r, g, b, 0]
        }
    }

    /// The client destroyed the surface or its role; cleanup drops it.
    pub(crate) fn gone(&self) -> bool {
        self.obj
            .handle()
            .upgrade()
            .is_none_or(|handle| self.gone_on(&handle, true))
    }

    pub(super) fn gone_on(
        &self,
        handle: &wayland_backend::server::Handle,
        check_tracked: bool,
    ) -> bool {
        let dead = |id| handle.object_info(id).is_err();

        // Only wl_surface and xdg_toplevel notify cleanup of their destruction.
        (check_tracked && (dead(self.obj.id()) || self.top.as_ref().is_some_and(|o| dead(o.id()))))
            || self.dead_sub()
            || self.popup.as_ref().is_some_and(|p| dead(p.role.id()))
            || self.ime_popup.as_ref().is_some_and(|p| dead(p.role.id()))
            || self.layer.as_ref().is_some_and(|o| dead(o.id()))
            || self.lock.as_ref().is_some_and(|o| !o.is_alive())
    }

    /// Applies current theme colors to the border.
    pub(crate) fn set_outline(&mut self, outline: wm_core::config::Outline) {
        self.outline = outline;
        self.border_color = self.outline_color(self.active);
        self.handle_color = self.handle_target(self.active);
    }

    /// What app rules match this window by.
    pub(crate) fn window(&self) -> wm_core::config::Window<'_> {
        wm_core::config::Window {
            app_id: self.app_id.as_deref(),
            tag: self.tag.as_deref(),
        }
    }

    pub(crate) fn placement<'a>(
        &self,
        apps: &'a [wm_core::config::App],
    ) -> Option<&'a wm_core::config::App> {
        wm_core::config::App::placement(apps, self.window())
    }

    pub(super) fn starts_floating(&self, apps: &[wm_core::config::App], model: &Desktop) -> bool {
        let target = self
            .placement(apps)
            .and_then(|rule| rule.workspace)
            .unwrap_or(model.active_workspace());
        self.prefers_float(apps, model, target)
    }

    fn prefers_float(
        &self,
        apps: &[wm_core::config::App],
        model: &Desktop,
        workspace: usize,
    ) -> bool {
        model
            .float_preference(
                workspace,
                wm_core::config::App::float_rule(apps, self.window()),
                self.initial_float,
            )
            .unwrap_or_else(|| {
                self.limits.starts_floating(
                    self.parent_id.is_some(),
                    self.x.preferred.is_some() || self.is_dialog(),
                )
            })
    }

    /// Whether the surface has an assigned role (excluding an unparented `pending_popup`).
    pub(crate) fn has_assigned_role(&self) -> bool {
        self.drag_icon
            || self.top.is_some()
            || self.xrole
            || self.x.window.is_some()
            || self.layer.is_some()
            || self.lock.is_some()
            || self.sub.is_some()
            || self.popup.is_some()
            || self.ime_popup.is_some()
    }

    /// Whether the surface plays a role: toplevel, popup (including unparented
    /// `xdg_popup`), layer, subsurface, X11 window or input method popup.
    /// The Xwayland client's cursor surface has no X role, so it stays a cursor candidate.
    pub(crate) fn has_role(&self) -> bool {
        self.has_assigned_role()
            || self
                .pending_popup
                .as_ref()
                .is_some_and(wayland_server::Resource::is_alive)
    }

    /// The tile drawn for this window when wm wants it at `rect`. A bordered
    /// floating toplevel hugs its committed buffer, since the client picks its
    /// final size (size increments, min and max); the edges a resize drag holds
    /// still stay put. Other windows fill `rect`.
    pub fn tile(&self, rect: Rect, floating: bool, border: bool) -> Rect {
        let hugs = floating
            && border
            && self.top.is_some()
            && self.has_committed_buffer
            && self.image_w > 0
            && self.image_h > 0;

        if !hugs {
            return rect;
        }

        let border = self.border_width();
        let geometry = self.geometry_rect();
        let width = geometry.w + 2 * border;
        let height = geometry.h + 2 * border;

        let x = if self.anchor_buffer.0 {
            rect.x + rect.w - width
        } else {
            rect.x
        };

        let y = if self.anchor_buffer.1 {
            rect.y + rect.h - height
        } else {
            rect.y
        };

        Rect::new(x, y, width, height)
    }

    fn preferred_rect(&self, model: &Desktop, area: Rect) -> Rect {
        let center = self.parent_id.and_then(|id| model.rect(id)).unwrap_or(area);
        let geometry = self.geometry_rect();
        let rect = self.limits.centered(
            (center.x + center.w / 2, center.y + center.h / 2),
            self.x.preferred.unwrap_or((geometry.w, geometry.h)),
            self.border_width(),
        );
        wm_core::floating::keep_corner(rect, area, area)
    }

    /// Late roles and constraints are placement hints, not activation
    /// requests. Never undo a manual return to tiling.
    pub(crate) fn float_from_hint(
        &mut self,
        model: &mut Desktop,
        apps: &[wm_core::config::App],
        trace: &mut Trace,
    ) -> bool {
        if !self.mapped || self.ever_floated {
            return false;
        }
        let Some(workspace) = model.workspace_of(self.id) else {
            return false;
        };
        if !self.prefers_float(apps, model, workspace) {
            return false;
        }
        let rect = self.preferred_rect(model, model.workspace_area(workspace));
        if !model.float_from_hint(self.id, rect) {
            return false;
        }
        self.ever_floated = true;
        self.prefer_size = self.top.is_some();
        self.configured = None;
        self.resize_serial = None;
        trace.push(Event::Float(self.id, true));
        true
    }

    pub fn map_window(
        &mut self,
        model: &mut Desktop,
        apps: &[wm_core::config::App],
        bounds: Rect,
        trace: &mut Trace,
    ) {
        let rule = self.placement(apps);
        let geometry = self.starts_floating(apps, model).then(|| {
            let area = rule.and_then(|rule| rule.workspace).map_or_else(
                || model.usable_area(),
                |workspace| model.workspace_area(workspace),
            );
            self.preferred_rect(
                model,
                if area.w > 0 && area.h > 0 {
                    area
                } else {
                    bounds
                },
            )
        });
        model.insert_with_geometry(self.id, rule, geometry);
        self.apply_initial_fullscreen(model);

        if geometry.is_some() {
            self.prefer_size = false;
            self.ever_floated = true;
            trace.push(Event::Float(self.id, true));
        }
    }
}

impl State {
    /// An unmaximize request cannot override an explicit tiling rule. User
    /// actions (including Mod+T and interactive moves) still take precedence.
    pub(crate) fn client_set_floating(&mut self, id: u32, on: bool) {
        if on
            && self.surfaces.iter().find(|s| s.id == id).is_some_and(|s| {
                wm_core::config::App::float_rule(&self.style.apps, s.window()) == Some(false)
            })
        {
            return;
        }
        self.set_floating(id, on, None);
    }

    pub(crate) fn minimized(&self, surface: &Surface) -> bool {
        surface.x.transient_minimized || self.model.minimized(surface.id)
    }

    fn change_minimized(&mut self, id: u32, minimized: bool) -> bool {
        let Some(surface) = self.surfaces.iter_mut().find(|surface| surface.id == id) else {
            return false;
        };

        if !surface.mapped || surface.x.override_redirect {
            return false;
        }

        if surface.x.floating {
            if surface.x.transient_minimized == minimized {
                return false;
            }

            surface.x.transient_minimized = minimized;
            return true;
        }

        self.model.set_minimized(id, minimized)
    }

    pub(crate) fn restore_minimized(&mut self, id: u32) {
        self.change_minimized(id, false);
    }

    pub(crate) fn set_minimized(&mut self, id: u32, minimized: bool) {
        let releases_focus = minimized && self.model.current() == Some(id);

        if !self.change_minimized(id, minimized) {
            return;
        }

        if releases_focus {
            self.demand_focus = None;
        }

        if minimized {
            self.cancel_window_drag(id);
        }

        self.arrange();
    }
}
