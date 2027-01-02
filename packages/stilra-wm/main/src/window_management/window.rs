use super::*;
use crate::drag::DragState as _;
use crate::drag::float::DragFloatState as _;
use crate::window_management::arrange::ArrangeState as _;
pub use wm_commit_apply::window::WindowSurface;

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
