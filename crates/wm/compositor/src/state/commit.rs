use super::*;

impl State {
    pub fn commit_now(&mut self, obj: &WlSurface, callbacks: Option<usize>) -> bool {
        let Some(i) = self.surfaces.iter().position(|s| s.obj == *obj) else {
            return false;
        };
        if self.defer_dma(i, callbacks) {
            return false;
        }
        self.apply_commit(i);
        true
    }

    #[expect(
        clippy::too_many_lines,
        clippy::excessive_nesting,
        clippy::cognitive_complexity,
        reason = "quality backlog: surface commit"
    )]
    pub(crate) fn apply_commit(&mut self, index: usize) {
        let bounds = self.bounds();
        let s = &self.surfaces[index];
        let popup_rect = s.popup.as_ref().and_then(|_| self.popup_rect(s.id));
        let s = &mut self.surfaces[index];
        s.apply_representation(&mut self.trace);
        s.apply_color(&mut self.trace);
        if let Some(region) = s.pending_opaque.take() {
            s.opaque = region;
        }
        let lease = self.surfaces[index]
            .pending
            .as_ref()
            .and_then(Option::as_ref)
            .and_then(crate::render::direct::DirectPresent::from_resource);
        let retain = self.retain_candidate(index);
        let direct = self.prepare_import(index, retain);
        let s = &mut self.surfaces[index];
        crate::render::hdr_surface::begin(s);
        s.commit_generation = s.commit_generation.wrapping_add(1);
        if let Some(serial) = s.xpending.take() {
            s.xserial = Some(serial);
            self.xwindows_changed = true;
        }
        let limits_changed =
            s.limits.min != s.pending_limits.min || s.limits.max != s.pending_limits.max;
        let became_fixed = !s.limits.fixed() && s.pending_limits.fixed();
        s.limits = s.pending_limits;
        let mut map_change = s.layer.is_some() && s.layer_layout != s.pending_layer;
        if map_change {
            if s.stack != s.pending_layer.stack
                && let Some(rect) = s.rect
            {
                self.dirty.add(rect);
            }
            s.layer_layout = s.pending_layer;
            s.stack = s.layer_layout.stack;
        }
        let old_format = (s.alpha, s.image_w, s.image_h);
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
                let r = s.layer_layout.rect(if s.layer_layout.zone < 0 {
                    bounds
                } else {
                    self.model.usable_area()
                });
                self.serial = self.serial.wrapping_add(1);
                role.configure(self.serial, r.w as u32, r.h as u32);
                s.configured = Some((r.w, r.h, false, false));
            } else if s.top.is_some() {
                s.prefer_size = s.starts_floating(&self.apps, &self.model);
                s.queue_initial_toplevel_configure(&self.model, bounds);
            }
        }
        if let Some(buffer) = s.pending.take() {
            s.has_committed_buffer = buffer.is_some();
            let next = buffer
                .as_ref()
                .filter(|b| b.data::<crate::handlers::linux_dmabuf::Image>().is_some())
                .cloned();
            if next.is_none() {
                s.dma.leave_copy_path();
            }
            if s.dma.current != next {
                self.dma_release
                    .retire(std::mem::replace(&mut s.dma.current, next));
            }
            match buffer {
                Some(buf) => {
                    let role = s.top.is_some()
                        || s.xclient.is_some()
                        || s.layer.is_some()
                        || s.sub.is_some()
                        || s.popup.is_some();
                    let dma = role && buf.data::<crate::handlers::linux_dmabuf::Image>().is_some();
                    let imported = dma && self.import_dma(index, &buf);
                    let s = &mut self.surfaces[index];
                    if let Some(b) = buf.data::<Buffer>().filter(|_| role) {
                        let w = b.w.min(self.w);
                        let h = b.h.min(self.h);
                        let new_image = !s.mapped
                            || w != s.image_w
                            || h != s.image_h
                            || b.alpha != s.alpha
                            || b.ten_bit != s.ten_bit;
                        s.ten_bit = b.ten_bit;
                        if new_image {
                            if let Some(rect) = s.rect {
                                self.dirty.add(rect)
                            }
                            s.damage.clear();
                            s.damage.add(Rect::new(0, 0, w, h))
                        }
                        if !retain {
                            let bytes = w as usize * h as usize * 4;
                            if s.pixels.len() != bytes {
                                s.pixels = PixelStorage::new(bytes)
                            }
                            s.solid_rows
                                .resize(if b.alpha { h as usize } else { 0 }, None);
                        }
                        s.image_w = w;
                        s.image_h = h;
                        s.alpha = b.alpha;
                        if retain {
                            let last = b.offset + (h as usize - 1) * b.stride + w as usize * 4 - 1;
                            if !b.map.copy_rows(last, 1, &mut [0], 1, 1, 1) {
                                s.obj.post_error(0u32, "unreadable shm buffer");
                                return;
                            }
                            let changed_buffer =
                                s.held.as_ref().is_none_or(|frame| frame.buffer() != &buf);
                            s.held = lease;
                            s.hdr = None;
                            if changed_buffer && s.damage.is_empty() {
                                self.dirty.add(bounds);
                            }
                        }
                        for r in s.damage.iter().filter(|_| !retain) {
                            let r = r.clip(Rect::new(0, 0, w, h));
                            if r.w == 0 || r.h == 0 {
                                continue;
                            }
                            if let Some(image) = direct {
                                if !b.import(image, r, &mut self.frame, self.w, &mut s.pixels) {
                                    self.dirty.add(image.visible);
                                    s.obj.post_error(0u32, "unreadable shm buffer");
                                    return;
                                }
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
                                s.obj.post_error(0u32, "unreadable shm buffer");
                                return;
                            }
                        }
                    }
                    if imported || (role && buf.data::<Buffer>().is_some()) {
                        let (w, h) = (s.image_w, s.image_h);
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
                            s.settings = self.window.resolve(&self.apps, s.app_id.as_deref());
                            s.map_generation += 1;
                            s.mapped = true;
                            map_change = true;
                            if s.top.is_some() || (s.xwindow.is_some() && !s.xfloating) {
                                s.map_window(&mut self.model, &self.apps, bounds, &mut self.trace);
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
                        if s.layer.is_some() {
                            s.pending_layer = layers::LayerLayout {
                                stack: s.initial_layer,
                                ..Default::default()
                            };
                            s.layer_layout = s.pending_layer;
                            s.stack = s.initial_layer;
                        }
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
        if self.surfaces[index].held.is_none() {
            crate::render::hdr_surface::import(self, index);
        }
        let s = &self.surfaces[index];
        if self.effects_enabled {
            if s.rect.is_some() {
                let buffer = s.buffer_rect();
                for r in s.damage.iter() {
                    let area = Rect::new(
                        buffer.x.saturating_add(r.x),
                        buffer.y.saturating_add(r.y),
                        r.w,
                        r.h,
                    )
                    .clip(s.content());
                    self.dirty.add(area);
                    self.backdrop.damage(s.id, area, &mut self.dirty);
                }
            }
        } else {
            crate::render::visibility::project(
                &mut self.dirty,
                &self.surfaces,
                index,
                self.model.stack().next().is_some(),
            );
        }
        let s = &mut self.surfaces[index];
        s.commit_feedback(&mut self.trace);
        if let Some(gpu) = &mut self.gpu {
            gpu.damage(s);
        }
        s.committed_callbacks = s.callbacks.len();
        s.damage.clear();
        let effect_change = old_format.0 != s.alpha
            || s.force_opaque && (old_format.1, old_format.2) != (s.image_w, s.image_h);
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
        if effect_change && !map_change {
            self.resolve_effects();
        }
        if map_change {
            self.arrange()
        }
    }
}
