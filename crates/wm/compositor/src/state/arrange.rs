use super::*;

impl State {
    pub fn arrange(&mut self) {
        self.xwindows_changed = true;
        let current = self.model.current();
        let full = current.filter(|&id| self.model.fullscreen(id));
        let overlay = self
            .surfaces
            .iter()
            .rev()
            .find(|s| s.layer.is_some() && s.mapped && s.interactive)
            .map(|s| s.id);
        let focus = overlay.or(current);
        let bounds = self.bounds();
        for s in &mut self.surfaces {
            if s.sub.is_some() || s.popup.is_some() || s.xfloating {
                continue;
            }
            let rect = if !s.mapped {
                None
            } else if s.layer.is_some() {
                Some(layer_rect(bounds, s))
            } else if let Some(id) = full {
                (s.id == id).then_some(bounds)
            } else {
                self.model.rect(s.id)
            };
            let active = focus == Some(s.id);
            let border = s.layer.is_none() && full != Some(s.id);
            if rect != s.rect || s.border != border {
                if let Some(r) = s.rect {
                    self.dirty.add(r)
                }
                if let Some(r) = rect {
                    self.dirty.add(r)
                }
            } else if active != s.active
                && border
                && let Some(r) = rect
            {
                self.dirty.borders(r)
            }
            if let (Some(role), Some(r)) = (&s.layer, rect) {
                let cfg = (r.w, r.h, false, false);
                if s.configured != Some(cfg) {
                    self.serial = self.serial.wrapping_add(1);
                    role.configure(self.serial, r.w as u32, r.h as u32);
                    s.configured = Some(cfg);
                }
            }
            s.rect = rect;
            s.active = active;
            s.border = border;
            if rect.is_some() && s.top.is_some() {
                let r = s.content();
                s.next_configure = Some((r.w.max(1), r.h.max(1), active, full == Some(s.id)))
            }
        }
        self.update_stack_roots();
        self.position_children();
        self.position_popups();
        crate::render::hdr_surface::visibility(self);
        self.resolve_effects();
        let popup = self
            .surfaces
            .iter()
            .rev()
            .find(|s| {
                s.rect.is_some() && s.popup.as_ref().is_some_and(|p| p.grabbed && !p.dismissed)
            })
            .map(|s| s.id);
        self.change_focus(popup.or(focus));
    }
    /// The generated xdg API consumes an owned state array. Serialize it once
    /// after dispatch, coalescing changes to the same toplevel within a batch.
    pub fn flush_configures(&mut self) {
        for s in &mut self.surfaces {
            if s.resize_serial.is_some() && self.model.floating(s.id) {
                continue;
            }
            let Some(cfg) = s.next_configure.take() else {
                continue;
            };
            let (w, h, active, full) = cfg;
            let (w, h) = if s.prefer_size { (0, 0) } else { (w, h) };
            let cfg = (w, h, active, full);
            if Some(cfg) == s.configured {
                continue;
            }
            let (Some(top), Some(xdg)) = (&s.top, &s.xdg) else {
                continue;
            };

            let mut states = Vec::with_capacity(8);
            let mode = if full {
                xdg_toplevel::State::Fullscreen
            } else {
                xdg_toplevel::State::Maximized
            };
            if full || (!s.prefer_size && !self.model.floating(s.id)) {
                states.extend((mode as u32).to_ne_bytes());
            }
            if active {
                states.extend((xdg_toplevel::State::Activated as u32).to_ne_bytes())
            }

            top.configure(w, h, states);
            self.serial = self.serial.wrapping_add(1);
            xdg.configure(self.serial);
            if self.model.floating(s.id) {
                s.resize_serial = Some(self.serial);
            }
            s.configured = Some(cfg);
        }
    }
}
