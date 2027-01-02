use crate::toplevel::ToplevelSurface as _;
use wayland_server::Resource as _;
use wm_core_api::layout::Rect;
use wm_desktop_model::focus::Desktop;
use wm_render::subsurface_cache::SubsurfacesCacheSurfaceOps as _;
use wm_state::Surface;
use wm_surface_model::roles::Dialog;
use wm_trace_model::{Event, Trace};

/// Window behaviour of the surface.
pub trait WindowSurface {
    /// The client destroyed the surface or its role; cleanup drops it.
    fn gone(&self) -> bool;
    fn gone_on(&self, handle: &wayland_backend::server::Handle) -> bool;
    /// Applies current theme colors to the border.
    fn set_outline(&mut self, outline: wm_settings::config::Outline);
    /// What app rules match this window by.
    fn window(&self) -> wm_settings::config::Window<'_>;
    fn placement<'a>(
        &self,
        apps: &'a [wm_settings::config::App],
    ) -> Option<&'a wm_settings::config::App>;
    fn starts_floating(&self, apps: &[wm_settings::config::App], model: &Desktop) -> bool;
    fn prefers_float(
        &self,
        apps: &[wm_settings::config::App],
        model: &Desktop,
        workspace: usize,
    ) -> bool;
    fn preferred_rect(&self, model: &Desktop, area: Rect) -> Rect;
    /// Late roles and constraints are placement hints, not activation
    /// requests. Never undo a manual return to tiling.
    fn float_from_hint(
        &mut self,
        model: &mut Desktop,
        apps: &[wm_settings::config::App],
        trace: &mut Trace,
    ) -> bool;
    fn map_window(
        &mut self,
        model: &mut Desktop,
        apps: &[wm_settings::config::App],
        bounds: Rect,
        trace: &mut Trace,
    );
}

impl WindowSurface for Surface {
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

    fn set_outline(&mut self, outline: wm_settings::config::Outline) {
        self.decoration.outline = outline;
        self.decoration.border_color = self.outline_color(self.active);
        self.decoration.indicator.handle_color = self.handle_target(self.active);
    }

    fn window(&self) -> wm_settings::config::Window<'_> {
        wm_settings::config::Window {
            app_id: self.window.app_id.as_deref(),
            tag: self.window.tag.as_deref(),
        }
    }

    #[inline]
    fn placement<'a>(
        &self,
        apps: &'a [wm_settings::config::App],
    ) -> Option<&'a wm_settings::config::App> {
        wm_settings::config::App::placement(apps, self.window())
    }

    fn starts_floating(&self, apps: &[wm_settings::config::App], model: &Desktop) -> bool {
        let target = self
            .placement(apps)
            .and_then(|rule| rule.workspace)
            .unwrap_or(model.active_workspace());
        self.prefers_float(apps, model, target)
    }

    fn prefers_float(
        &self,
        apps: &[wm_settings::config::App],
        model: &Desktop,
        workspace: usize,
    ) -> bool {
        model
            .float_preference(
                workspace,
                wm_settings::config::App::float_rule(apps, self.window()),
                self.window.initial_float,
            )
            .unwrap_or_else(|| {
                self.window.limits.starts_floating(
                    self.window.parent_id.is_some(),
                    self.x.preferred.is_some() || self.window.dialog != Dialog::None,
                )
            })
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
        wm_core_api::floating::keep_corner(rect, area, area)
    }

    fn float_from_hint(
        &mut self,
        model: &mut Desktop,
        apps: &[wm_settings::config::App],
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
        apps: &[wm_settings::config::App],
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
