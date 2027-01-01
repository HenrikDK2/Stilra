//! The configures a toplevel gets, and fullscreen asked for before its first buffer.
use crate::state::{Configure, Surface};
use crate::window_management::window::WindowSurface as _;
use wm_core::focus::Desktop;
use wm_core::layout::Rect;
use wm_surface_model::roles::Opening;

pub(crate) trait ToplevelSurface {
    fn take_toplevel_configure(&mut self, model: &Desktop) -> Option<Configure>;

    fn queue_initial_toplevel_configure(
        &mut self,
        model: &Desktop,
        bounds: Rect,
        apps: &[wm_core::config::App],
    );

    fn apply_initial_fullscreen(&mut self, model: &mut Desktop);
}

impl ToplevelSurface for Surface {
    fn take_toplevel_configure(&mut self, model: &Desktop) -> Option<Configure> {
        let Configure {
            w,
            h,
            active,
            fullscreen: full,
        } = self.configures.next?;

        if self.window.resize_serial.is_some()
            && self
                .configures
                .sent
                .is_some_and(|cfg| cfg.fullscreen == full)
            && model.floating(self.id)
        {
            return None;
        }

        self.configures.next = None;

        if full && self.mapped {
            // The fullscreen buffer must not become the saved floating size.
            self.window.prefer_size = false;
        }

        let (w, h) = if self.window.prefer_size && !full {
            (0, 0)
        } else {
            (w, h)
        };

        Some(Configure {
            w,
            h,
            active,
            fullscreen: full,
        })
    }

    fn queue_initial_toplevel_configure(
        &mut self,
        model: &Desktop,
        bounds: Rect,
        apps: &[wm_core::config::App],
    ) {
        let rule = self.placement(apps);
        let full = self.window.toplevel.is_some() && self.window.opening == Opening::Fullscreen;
        let rect = if full {
            bounds
        } else {
            model
                .reserved_opening(rule)
                .unwrap_or_else(|| model.next_window())
                .inset_by(self.border_width())
        };
        let active = rule.is_none_or(|app| !app.silent);
        self.configures.next = Some(Configure {
            w: rect.w.max(1),
            h: rect.h.max(1),
            active,
            fullscreen: full,
        });
    }

    fn apply_initial_fullscreen(&mut self, model: &mut Desktop) {
        if self.window.toplevel.is_some()
            && std::mem::take(&mut self.window.opening) == Opening::Fullscreen
        {
            model.set_fullscreen(self.id, true);
        }
    }
}
