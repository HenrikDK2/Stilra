use super::*;
use crate::commit::subsurfaces::cache::SubsurfacesCacheSurfaceOps as _;
use crate::drag::DragState as _;
use crate::drag::float::DragFloatState as _;
use crate::window_management::arrange::ArrangeState as _;
use crate::window_management::toplevel::ToplevelSurface as _;
use wm_surface_model::roles::Dialog;

/// Window behaviour of the surface.
pub trait WindowSurface {
    /// Configured border color for a focus state.
    fn outline_color(&self, active: bool) -> [u8; 4];
    /// Handle bar color for a focus state: the active color while marked, else clear.
    fn handle_target(&self, active: bool) -> [u8; 4];
    /// The client destroyed the surface or its role; cleanup drops it.
    fn gone(&self) -> bool;
    fn gone_on(&self, handle: &wayland_backend::server::Handle) -> bool;
    /// Applies current theme colors to the border.
    fn set_outline(&mut self, outline: wm_core::config::Outline);
    /// What app rules match this window by.
    fn window(&self) -> wm_core::config::Window<'_>;
    fn placement<'a>(&self, apps: &'a [wm_core::config::App]) -> Option<&'a wm_core::config::App>;
    fn starts_floating(&self, apps: &[wm_core::config::App], model: &Desktop) -> bool;
    fn prefers_float(
        &self,
        apps: &[wm_core::config::App],
        model: &Desktop,
        workspace: usize,
    ) -> bool;
    /// Whether the surface has an assigned role (excluding an unparented `popups.pending`).
    fn has_assigned_role(&self) -> bool;
    /// Whether the surface plays a role: toplevel, popup (including unparented
    /// `xdg_popup`), layer, subsurface, X11 window or input method popup.
    /// The Xwayland client's cursor surface has no X role, so it stays a cursor candidate.
    fn has_role(&self) -> bool;
    /// The tile drawn for this window when wm wants it at `rect`. A bordered
    /// floating toplevel hugs its committed buffer, since the client picks its
    /// final size (size increments, min and max); the edges a resize drag holds
    /// still stay put. Other windows fill `rect`.
    fn tile(&self, rect: Rect, floating: bool, border: bool) -> Rect;
    fn preferred_rect(&self, model: &Desktop, area: Rect) -> Rect;
    /// Late roles and constraints are placement hints, not activation
    /// requests. Never undo a manual return to tiling.
    fn float_from_hint(
        &mut self,
        model: &mut Desktop,
        apps: &[wm_core::config::App],
        trace: &mut Trace,
    ) -> bool;
    fn map_window(
        &mut self,
        model: &mut Desktop,
        apps: &[wm_core::config::App],
        bounds: Rect,
        trace: &mut Trace,
    );
}

impl WindowSurface for Surface {
    fn outline_color(&self, active: bool) -> [u8; 4] {
        if active && self.decoration.indicator.marked && !self.decoration.indicator.handle {
            self.decoration.outline.active
        } else if self.decoration.indicator.handle {
            // The handle marks focus; windows carry no inactive outline beside it.
            let [r, g, b, _] = self.decoration.outline.inactive;

            [r, g, b, 0]
        } else {
            self.decoration.outline.inactive
        }
    }

    fn handle_target(&self, active: bool) -> [u8; 4] {
        let [r, g, b, a] = self.decoration.outline.active;

        if active && self.decoration.indicator.marked && self.decoration.indicator.handle {
            [r, g, b, a]
        } else {
            [r, g, b, 0]
        }
    }

    fn gone(&self) -> bool {
        self.obj
            .handle()
            .upgrade()
            .is_none_or(|handle| self.gone_on(&handle))
    }

    fn gone_on(&self, handle: &wayland_backend::server::Handle) -> bool {
        let dead = |id| handle.object_info(id).is_err();

        dead(self.obj.id())
            || self.window.toplevel.as_ref().is_some_and(|o| dead(o.id()))
            || self.dead_sub()
            || self.popups.xdg.as_ref().is_some_and(|p| dead(p.role.id()))
            || self
                .popups
                .input_method
                .as_ref()
                .is_some_and(|p| dead(p.role.id()))
            || self.layer_shell.role.as_ref().is_some_and(|o| dead(o.id()))
            || self.lock.as_ref().is_some_and(|o| !o.is_alive())
    }

    fn set_outline(&mut self, outline: wm_core::config::Outline) {
        self.decoration.outline = outline;
        self.decoration.border_color = self.outline_color(self.active);
        self.decoration.indicator.handle_color = self.handle_target(self.active);
    }

    fn window(&self) -> wm_core::config::Window<'_> {
        wm_core::config::Window {
            app_id: self.window.app_id.as_deref(),
            tag: self.window.tag.as_deref(),
        }
    }

    #[inline]
    fn placement<'a>(&self, apps: &'a [wm_core::config::App]) -> Option<&'a wm_core::config::App> {
        wm_core::config::App::placement(apps, self.window())
    }

    fn starts_floating(&self, apps: &[wm_core::config::App], model: &Desktop) -> bool {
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
                self.window.initial_float,
            )
            .unwrap_or_else(|| {
                self.window.limits.starts_floating(
                    self.window.parent_id.is_some(),
                    self.x.preferred.is_some() || self.window.dialog != Dialog::None,
                )
            })
    }

    fn has_assigned_role(&self) -> bool {
        self.drag.role
            || self.window.toplevel.is_some()
            || self.xwayland.role
            || self.x.window.is_some()
            || self.layer_shell.role.is_some()
            || self.lock.is_some()
            || self.sub.is_some()
            || self.popups.xdg.is_some()
            || self.popups.input_method.is_some()
    }

    fn has_role(&self) -> bool {
        self.has_assigned_role()
            || self
                .popups
                .pending
                .as_ref()
                .is_some_and(wayland_server::Resource::is_alive)
    }

    fn tile(&self, rect: Rect, floating: bool, border: bool) -> Rect {
        let hugs = floating
            && border
            && self.window.toplevel.is_some()
            && self.image.committed
            && self.image.w > 0
            && self.image.h > 0;

        if !hugs {
            return rect;
        }

        let border = self.border_width();
        let geometry = self.geometry_rect();
        let width = geometry.w + 2 * border;
        let height = geometry.h + 2 * border;

        let x = if self.window.anchor_buffer.0 {
            rect.x + rect.w - width
        } else {
            rect.x
        };

        let y = if self.window.anchor_buffer.1 {
            rect.y + rect.h - height
        } else {
            rect.y
        };

        Rect::new(x, y, width, height)
    }

    fn preferred_rect(&self, model: &Desktop, area: Rect) -> Rect {
        let center = self
            .window
            .parent_id
            .and_then(|id| model.rect(id))
            .unwrap_or(area);
        let geometry = self.geometry_rect();
        let rect = self.window.limits.centered(
            (center.x + center.w / 2, center.y + center.h / 2),
            self.x.preferred.unwrap_or((geometry.w, geometry.h)),
            self.border_width(),
        );
        wm_core::floating::keep_corner(rect, area, area)
    }

    fn float_from_hint(
        &mut self,
        model: &mut Desktop,
        apps: &[wm_core::config::App],
        trace: &mut Trace,
    ) -> bool {
        if !self.mapped || self.window.ever_floated {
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
        self.window.ever_floated = true;
        self.window.prefer_size = self.window.toplevel.is_some();
        self.configures.sent = None;
        self.window.resize_serial = None;
        trace.push(Event::Float(self.id, true));
        true
    }

    fn map_window(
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
            self.window.prefer_size = false;
            self.window.ever_floated = true;
            trace.push(Event::Float(self.id, true));
        }
    }
}

/// Window behaviour of the compositor.
pub(crate) trait WindowState {
    /// An unmaximize request cannot override an explicit tiling rule. User
    /// actions (including Mod+T and interactive moves) still take precedence.
    fn client_set_floating(&mut self, id: u32, on: bool);
    fn minimized(&self, surface: &Surface) -> bool;
    fn change_minimized(&mut self, id: u32, minimized: bool) -> bool;
    fn restore_minimized(&mut self, id: u32);
    fn set_minimized(&mut self, id: u32, minimized: bool);
}

impl WindowState for State {
    fn client_set_floating(&mut self, id: u32, on: bool) {
        if on
            && self.surfaces.iter().find(|s| s.id == id).is_some_and(|s| {
                wm_core::config::App::float_rule(&self.style.apps, s.window()) == Some(false)
            })
        {
            return;
        }
        self.set_floating(id, on, None);
    }

    #[inline]
    fn minimized(&self, surface: &Surface) -> bool {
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

    #[inline]
    fn restore_minimized(&mut self, id: u32) {
        self.change_minimized(id, false);
    }

    fn set_minimized(&mut self, id: u32, minimized: bool) {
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
