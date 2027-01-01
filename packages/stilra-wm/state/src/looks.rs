//! What a surface looks like, which layer it is and which exclude rule covers it,
//! read from surface state for every layer above.

use crate::Surface;
use wm_core_api::layout::Rect;
use wm_settings::config::{ExcludeMode, ExcludeRule};

/// Surfaces walked up from a subsurface or popup to its toplevel or layer surface.
const MAX_PARENT_DEPTH: usize = 16;

impl Surface {
    /// Configured border color for a focus state.
    #[inline]
    pub fn outline_color(&self, active: bool) -> [u8; 4] {
        let decoration = &self.decoration;

        if active && decoration.indicator.marked && !decoration.indicator.handle {
            decoration.outline.active
        } else if decoration.indicator.handle {
            // The handle marks focus; windows carry no inactive outline beside it.
            let [r, g, b, _] = decoration.outline.inactive;

            [r, g, b, 0]
        } else {
            decoration.outline.inactive
        }
    }

    /// Handle bar color for a focus state: the active color while marked, else clear.
    pub fn handle_target(&self, active: bool) -> [u8; 4] {
        let decoration = &self.decoration;
        let [r, g, b, a] = decoration.outline.active;

        if active && decoration.indicator.marked && decoration.indicator.handle {
            [r, g, b, a]
        } else {
            [r, g, b, 0]
        }
    }

    /// The tile drawn for this window when wm wants it at `rect`. A bordered
    /// floating toplevel hugs its committed buffer, since the client picks its
    /// final size (size increments, min and max); the edges a resize drag holds
    /// still stay put. Other windows fill `rect`.
    pub fn tile(&self, rect: Rect, floating: bool, border: bool) -> Rect {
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

    #[inline]
    pub fn is_panel(&self) -> bool {
        self.layer_shell.role.is_some() && self.layer_shell.namespace == "panel"
    }

    /// Whether the surface is a wallpaper the backdrop can be made from.
    pub fn wallpaper_source(&self) -> bool {
        self.order.layer == -2
            && self.layer_shell.namespace == "wallpaper"
            && self.mapped
            && self.material.effects.blur == 0
            && self.material.effects.frost == 0
    }

    /// Whether the surface has an assigned role (excluding an unparented `popups.pending`).
    pub fn has_assigned_role(&self) -> bool {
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

    /// Whether the surface plays a role: toplevel, popup (including unparented
    /// `xdg_popup`), layer, subsurface, X11 window or input method popup.
    /// The Xwayland client's cursor surface has no X role, so it stays a cursor candidate.
    #[inline]
    pub fn has_role(&self) -> bool {
        self.has_assigned_role()
            || self
                .popups
                .pending
                .as_ref()
                .is_some_and(wayland_server::Resource::is_alive)
    }

    #[inline]
    pub fn is_wallpaper(&self) -> bool {
        self.layer_shell.role.is_some() && self.layer_shell.namespace == "wallpaper"
    }

    /// The strongest exclude rule matching this surface or any surface of `all` it
    /// belongs to (subsurface and popup parents, transient parents, up to its
    /// toplevel or layer surface). Mask wins over blur.
    pub fn exclude_mode(&self, rules: &[ExcludeRule], all: &[Surface]) -> Option<ExcludeMode> {
        if rules.is_empty() {
            return None;
        }

        let mut strongest = None;
        let mut current = Some(self);

        for _ in 0..MAX_PARENT_DEPTH {
            let Some(node) = current else {
                break;
            };

            let layer = node
                .layer_shell
                .role
                .as_ref()
                .map(|_| node.layer_shell.namespace.as_str());
            let app_id = node.window.app_id.as_deref();

            for rule in rules {
                if rule.matches(app_id, &node.window.title, layer) {
                    strongest = Some(stronger(strongest, rule.mode));
                }
            }

            if strongest == Some(ExcludeMode::Mask) {
                break;
            }

            current = node.drawn_for(all);
        }

        strongest
    }

    /// The surface this one is drawn for: subsurface or popup parent, else transient
    /// parent.
    fn drawn_for<'a>(&self, all: &'a [Surface]) -> Option<&'a Surface> {
        let object = self.sub.as_ref().map(|sub| &sub.parent).or(self
            .popups
            .xdg
            .as_ref()
            .map(|popup| &popup.parent));

        if let Some(object) = object {
            return all.iter().find(|other| other.obj == *object);
        }

        let id = self.window.parent_id?;

        all.iter().find(|other| other.id == id)
    }
}

fn stronger(held: Option<ExcludeMode>, mode: ExcludeMode) -> ExcludeMode {
    if held == Some(ExcludeMode::Mask) {
        ExcludeMode::Mask
    } else {
        mode
    }
}
