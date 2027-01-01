//! What a surface's role says about it.

use crate::{Configure, Surface};
use wayland_protocols_wlr::layer_shell::v1::server::zwlr_layer_surface_v1::KeyboardInteractivity;
use wm_core_api::layout::Rect;
use wm_desktop_model::focus::Desktop;

impl Surface {
    /// The queued configure, unless an interactive resize still waits for its buffer.
    pub fn take_toplevel_configure(&mut self, model: &Desktop) -> Option<Configure> {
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

    /// `Some(exclusive)` for a layer surface, `None` for other roles.
    pub fn layer_exclusive(&self) -> Option<bool> {
        self.layer_shell
            .role
            .is_some()
            .then(|| self.exclusive_keyboard())
    }

    #[inline]
    pub fn exclusive_keyboard(&self) -> bool {
        self.layer_shell.layout.keyboard == KeyboardInteractivity::Exclusive
    }

    pub fn is_notification(&self) -> bool {
        self.layer_shell.role.is_some()
            && self.layer_shell.namespace == wm_settings::config::NOTIFICATIONS_LAYER
    }

    #[inline]
    pub fn is_wallpaper(&self) -> bool {
        self.layer_shell.role.is_some() && self.layer_shell.namespace == "wallpaper"
    }

    pub fn arranged_layer_rect(&self) -> Rect {
        let layout = self.layer_shell.layout.to_physical(self.scale);
        let mut rect = layout.rect(self.layer_shell.bounds);

        // Look's fixed-size overlay has internal padding above its query.
        // A 56 px layer inset puts the visible query near 72 logical px.
        if self.layer_shell.namespace == "lookapp"
            && layout.stack == 2
            && layout.anchor.is_empty()
            && layout.zone <= 0
            && layout.size.0 > 0
            && layout.size.1 > 0
        {
            let top = self
                .layer_shell
                .bounds
                .y
                .saturating_add(self.scale.to_physical(56));
            rect.y = rect.y.min(top);
        }

        rect
    }
}
