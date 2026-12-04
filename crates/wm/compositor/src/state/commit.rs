use super::*;

impl State {
    pub fn commit_now(&mut self, obj: &WlSurface) {
        let bounds = self.bounds();
        let popup_rect = self
            .surfaces
            .iter()
            .find(|s| s.obj == *obj && s.popup.is_some())
            .and_then(|s| self.popup_rect(s.id));
        let Some(s) = self.surfaces.iter_mut().find(|s| s.obj == *obj) else {
            return;
        };
        s.commit_generation = s.commit_generation.wrapping_add(1);
        if let Some(serial) = s.xpending.take() {
            s.xserial = Some(serial);
            self.xwindows_changed = true;
        }
        let limits_changed =
            s.limits.min != s.pending_limits.min || s.limits.max != s.pending_limits.max;
        let became_fixed = !s.limits.fixed() && s.pending_limits.fixed();
        s.limits = s.pending_limits;
        let auto = s.initial_float.unwrap_or(
            s.limits.starts_floating(
                s.parent_id.is_some(),
                s.app_id
                    .as_deref()
                    .is_some_and(|id| wm_core::config::App::floats(&self.apps, id)),
            ),
        );
        let mut map_change = false;
        if !s.mapped && s.configured.is_none() {
            if let (Some(p), Some(x), Some((parent, r))) = (&s.popup, &s.xdg, popup_rect) {
                p.role.configure(
                    r.x.saturating_sub(parent.x),
                    r.y.saturating_sub(parent.y),
                    r.w,
                    r.h,
                );
                self.serial = self.serial.wrapping_add(1);
                x.configure(self.serial);
                s.configured = Some((r.w, r.h, false, false));
            } else if let Some(role) = &s.layer {
                let r = layer_rect(bounds, s);
                self.serial = self.serial.wrapping_add(1);
                role.configure(self.serial, r.w as u32, r.h as u32);
                s.configured = Some((r.w, r.h, false, false));
            } else if s.top.is_some() {
                let r = self.model.next_window().inset();
                s.prefer_size = auto;
                s.next_configure = Some((r.w.max(1), r.h.max(1), true, false));
            }
        }
        if let Some(buffer) = s.pending.take() {
            match buffer {
                Some(buf) => {
                    if let Some(b) = buf.data::<Buffer>()
                        && (s.top.is_some()
                            || s.xclient.is_some()
                            || s.layer.is_some()
                            || s.sub.is_some()
                            || s.popup.is_some())
                    {
                        let w = b.w.min(self.w);
                        let h = b.h.min(self.h);
                        let new_image =
                            !s.mapped || w != s.image_w || h != s.image_h || b.alpha != s.alpha;
                        if new_image {
                            if let Some(rect) = s.rect {
                                self.dirty.add(rect)
                            }
                            s.damage.clear();
                            s.damage.add(Rect::new(0, 0, w, h))
                        }
                        let bytes = w as usize * h as usize * 4;
                        if s.pixels.len() != bytes {
                            s.pixels = PixelStorage::new(bytes)
                        }
                        s.solid_rows
                            .resize(if b.alpha { h as usize } else { 0 }, None);
                        s.image_w = w;
                        s.image_h = h;
                        s.alpha = b.alpha;
                        for r in s.damage.iter() {
                            let r = r.clip(Rect::new(0, 0, w, h));
                            if r.w == 0 || r.h == 0 {
                                continue;
                            }
                            if !b.copy_damage(
                                r,
                                w as usize,
                                new_image,
                                &mut s.pixels,
                                &mut s.solid_rows,
                                &mut self.row_scratch,
                            ) {
                                obj.post_error(0u32, "unreadable shm buffer");
                                return;
                            }
                        }
                        if s.prefer_size && s.resize_serial.is_none() && self.model.floating(s.id) {
                            if let Some(r) = self.model.rect(s.id) {
                                let rect =
                                    s.limits.centered((r.x + r.w / 2, r.y + r.h / 2), (w, h));
                                self.model.place(s.id, rect);
                                if let Some(d) = self.drag.as_mut().filter(|d| d.id == s.id) {
                                    d.geometry.rebase(
                                        (self.host.position.0 as i32, self.host.position.1 as i32),
                                        self.model.rect(s.id).unwrap(),
                                    );
                                }
                                map_change = true;
                            }
                            s.prefer_size = false;
                        }
                        if !s.mapped {
                            s.mapped = true;
                            map_change = true;
                            if s.top.is_some() || (s.xwindow.is_some() && !s.xfloating) {
                                let center = s
                                    .parent_id
                                    .and_then(|id| self.model.rect(id))
                                    .unwrap_or(bounds);
                                let geometry = auto.then(|| {
                                    s.limits.centered(
                                        (center.x + center.w / 2, center.y + center.h / 2),
                                        (w, h),
                                    )
                                });
                                let rule = s
                                    .app_id
                                    .as_deref()
                                    .and_then(|id| wm_core::config::App::placement(&self.apps, id));
                                self.model.insert_with_geometry(s.id, rule, geometry);
                                if auto {
                                    s.prefer_size = false;
                                    s.ever_floated = true;
                                    self.trace.push(Event::Float(s.id, true));
                                }
                            }
                            if (s.top.is_some() || (s.xwindow.is_some() && !s.xoverride))
                                && !s.traced_map
                            {
                                self.trace.push(Event::Number("map", s.id.into()));
                                s.traced_map = true;
                            }
                            for out in &self.outputs {
                                if out.id().same_client_as(&s.obj.id()) {
                                    s.obj.enter(out)
                                }
                            }
                        }
                    }
                    if buf.is_alive() {
                        buf.release()
                    }
                }
                None => {
                    if s.mapped {
                        crate::input::release_window(
                            &mut self.keyboards,
                            s.id,
                            &mut self.serial,
                            self.mods,
                            self.focused.as_ref(),
                            &mut self.trace,
                        );
                        s.mapped = false;
                        s.pixels = PixelStorage::default();
                        s.solid_rows = Vec::new();
                        map_change = true;
                        self.model.remove(s.id);
                        s.resize_serial = None;
                        s.ever_floated = false;
                        s.prefer_size = false;
                        s.configured = None;
                        s.next_configure = None;
                    }
                }
            }
        }
        if s.rect.is_some() {
            let buffer = s.buffer_rect();
            let content = s.content();
            for r in s.damage.iter() {
                self.dirty.add(
                    Rect::new(
                        buffer.x.saturating_add(r.x),
                        buffer.y.saturating_add(r.y),
                        r.w,
                        r.h,
                    )
                    .clip(content),
                );
            }
        }
        s.committed_callbacks = s.callbacks.len();
        s.damage.clear();
        let id = s.id;
        let limits = s.limits;
        if became_fixed && s.mapped && !self.model.floating(id) {
            self.set_floating(id, true, None);
        }
        if limits_changed
            && self.model.floating(id)
            && let Some(r) = self.model.rect(id)
        {
            let rect = limits.centered((r.x + r.w / 2, r.y + r.h / 2), (r.w - 4, r.h - 4));
            if rect != r {
                self.model.place(id, rect);
                map_change = true;
            }
        }
        if map_change {
            self.arrange()
        }
    }
}
