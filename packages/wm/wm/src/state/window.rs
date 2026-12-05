use super::*;

impl Surface {
    pub fn buffer_rect(&self) -> Rect {
        self.buffer_rect_in(self.content())
    }

    /// Buffer rectangle when the content area is `c`.
    pub fn buffer_rect_in(&self, content: Rect) -> Rect {
        let x = if self.border && self.anchor_buffer.0 {
            content.x + content.w - self.image_w
        } else {
            content.x
        };

        let y = if self.border && self.anchor_buffer.1 {
            content.y + content.h - self.image_h
        } else {
            content.y
        };

        Rect::new(x, y, self.image_w, self.image_h)
    }

    /// Configured border color for a focus state.
    pub fn outline_color(&self, active: bool) -> [u8; 4] {
        if active {
            self.outline.active
        } else {
            self.outline.inactive
        }
    }

    pub fn content(&self) -> Rect {
        self.content_in(self.rect.unwrap_or_default())
    }

    /// Content area when the tile is `tile`.
    pub fn content_in(&self, tile: Rect) -> Rect {
        if self.border { tile.inset() } else { tile }
    }

    /// The client destroyed the surface or its role; cleanup drops it.
    pub(crate) fn gone(&self) -> bool {
        !self.obj.is_alive()
            || self.dead_sub()
            || self.popup.as_ref().is_some_and(|p| !p.role.is_alive())
            || self.top.as_ref().is_some_and(|o| !o.is_alive())
            || self.layer.as_ref().is_some_and(|o| !o.is_alive())
    }

    /// Resolves border colors from config and app rules; the border shows them at once.
    pub(crate) fn resolve_outline(
        &mut self,
        outline: wm_core::config::Outline,
        apps: &[wm_core::config::App],
    ) {
        self.outline = outline.resolve(apps, self.app_id.as_deref());
        self.border_color = self.outline_color(self.active);
    }

    fn placement<'a>(&self, apps: &'a [wm_core::config::App]) -> Option<&'a wm_core::config::App> {
        self.app_id
            .as_deref()
            .and_then(|id| wm_core::config::App::placement(apps, id))
    }

    pub(super) fn starts_floating(&self, apps: &[wm_core::config::App], model: &Desktop) -> bool {
        let target = self
            .placement(apps)
            .and_then(|rule| rule.workspace)
            .unwrap_or(model.active_workspace());
        if model.floating_mode(target) {
            return true;
        }

        self.initial_float.unwrap_or(
            self.limits.starts_floating(
                self.parent_id.is_some(),
                self.app_id
                    .as_deref()
                    .is_some_and(|id| wm_core::config::App::floats(apps, id)),
            ),
        )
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

        let width = self.image_w + 2 * wm_core::layout::BORDER;
        let height = self.image_h + 2 * wm_core::layout::BORDER;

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

    pub fn map_window(
        &mut self,
        model: &mut Desktop,
        apps: &[wm_core::config::App],
        bounds: Rect,
        trace: &mut Trace,
    ) {
        let center = self
            .parent_id
            .and_then(|id| model.rect(id))
            .unwrap_or(bounds);
        let rule = self.placement(apps);
        let geometry = self.starts_floating(apps, model).then(|| {
            self.limits.centered(
                (center.x + center.w / 2, center.y + center.h / 2),
                (self.image_w, self.image_h),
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
