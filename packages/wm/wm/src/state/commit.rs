use super::*;
use crate::handlers::single_pixel_buffer::SolidPixel;

impl State {
    #[expect(
        clippy::too_many_lines,
        clippy::excessive_nesting,
        clippy::cognitive_complexity,
        reason = "quality backlog: surface commit"
    )]
    pub(crate) fn apply_commit(&mut self, index: usize) {
        if self.first_buffer.is_some() {
            self.import_first_buffer(false);
        }

        self.sync_surface_scale(index);

        let bounds = self.bounds();
        let s = &self.surfaces[index];
        let popup_rect = s.popup.as_ref().and_then(|_| self.popup_rect(s.id));
        let s = &mut self.surfaces[index];

        if let Some(hint) = s.tearing.commit_slot(s.sub.is_some()).take() {
            s.tearing.current = hint;
        }

        let reconvert = s.apply_representation(&mut self.trace) && s.pending.as_set().is_none();

        self.commit_cursor_surface(index);

        let s = &mut self.surfaces[index];
        let color_changed = s.apply_color(&mut self.trace);

        if let Some(region) = s.pending_opaque.take() {
            s.opaque = region;
        }

        std::mem::take(&mut s.pending_input_region).apply(&mut s.input_region);

        let blur_changed = s
            .blur
            .commit_slot(s.sub.is_some())
            .take()
            .is_some_and(|region| s.blur.apply(&region, s.scale));

        let alpha_changed = s
            .alpha_modifier
            .commit_slot(s.sub.is_some())
            .take()
            .is_some_and(|factor| s.alpha_modifier.apply(factor));

        if let Some(kind) = s
            .content_type
            .commit_slot(s.sub.is_some())
            .take()
            .filter(|kind| s.content_type.apply(*kind))
        {
            let surface = s.id;
            self.trace.push(Event::Protocol(
                crate::handlers::protocol_trace::ProtocolEvent::ContentType { surface, kind },
            ));
        }

        let s = &self.surfaces[index];
        let lease = s
            .pending
            .as_set()
            .and_then(crate::render::direct::DirectPresent::from_resource);
        let s = &self.surfaces[index];

        if s.lazy && lease.is_none() && !s.pending.is_preserved() {
            // A buffer the staging path cannot take: read the texture back first,
            // or just forget it when the surface unmaps.
            if s.pending.as_set().is_some() {
                self.materialize_pixels(index);
            } else {
                self.drop_lazy(index);
            }
        }

        if !self.begin_scaled_import(index) {
            return;
        }

        // A placed buffer cannot use the unscaled plane or write-through paths.
        let resample = self.surfaces[index].scaling.resample;
        let retain = !resample && self.retain_candidate(index);
        let direct = self.prepare_import(index, retain).filter(|_| !resample);
        crate::render::hdr_surface::begin(&mut self.surfaces[index]);

        // P010 reconversion writes native words after the SDR mirror is swapped out.
        if reconvert {
            self.reconvert_yuv(index);
        }

        let s = &mut self.surfaces[index];
        crate::profile::surfaces::applied(s);

        if let Some(serial) = s.xpending.take() {
            s.xserial = Some(serial);
            self.xwindows_changed = true;
        }

        let limits_changed =
            s.limits.min != s.pending_limits.min || s.limits.max != s.pending_limits.max;
        let became_fixed = !s.limits.fixed() && s.pending_limits.fixed();
        s.limits = s.pending_limits;

        if let Some(geometry) = s.pending_geometry.take() {
            s.window_geometry = Some(geometry);
        }

        let mut map_change = s.layer.is_some() && s.layer_layout != s.pending_layer;
        let mut mapped_layer = None;
        let mut opened = None;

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
                let (local_x, local_y, w, h) = s.scale.rect_to_logical((
                    r.x.saturating_sub(parent.x),
                    r.y.saturating_sub(parent.y),
                    r.w,
                    r.h,
                ));
                p.role.configure(local_x, local_y, w, h);
                self.serial = self.serial.wrapping_add(1);
                x.configure(self.serial);
                s.configured = Some((r.w, r.h, false, false));
            } else if let Some(role) = &s.layer {
                // The first configure is sized for the surface's own output.
                let monitor = self
                    .outputs
                    .iter()
                    .position(|output| output.id == s.layer_output)
                    .unwrap_or(0);
                let area = if s.layer_layout.zone < 0 {
                    self.outputs[monitor].canvas
                } else {
                    self.model.monitor_area(monitor)
                };
                let r = s.layer_layout.to_physical(s.scale).rect(area);
                self.serial = self.serial.wrapping_add(1);
                let (w, h) = s.scale.size_to_logical((r.w, r.h));
                role.configure(self.serial, w as u32, h as u32);
                s.configured = Some((r.w, r.h, false, false));
            } else if s.top.is_some() {
                #[cfg(debug_assertions)]
                let withhold = std::env::var_os("WM_TEST_WITHHOLD_CONFIGURE").is_some();
                #[cfg(not(debug_assertions))]
                let withhold = false;

                if !withhold {
                    s.prefer_size = s.starts_floating(&self.apps, &self.model);
                    s.queue_initial_toplevel_configure(&self.model, bounds, &self.apps);
                }
            }
        }

        crate::profile::surfaces::attachment(s);

        if !s.pending.is_preserved() {
            let buffer = std::mem::take(&mut s.pending).into_set();
            s.solid_pixel = None;
            s.has_committed_buffer = buffer.is_some();
            let role = s.has_role();
            let next = buffer
                .as_ref()
                .filter(|b| b.data::<crate::handlers::linux_dmabuf::Image>().is_some())
                .cloned();
            if next.is_none() {
                s.dma.leave_copy_path();
            }

            let next = next.filter(|_| role);

            if s.dma.current != next {
                self.dma_release
                    .retire(std::mem::replace(&mut s.dma.current, next));
            }

            match buffer {
                Some(buf) => {
                    let imported = role && self.import_dma(index, &buf, retain);

                    if let Some(attachment) = lease.as_ref().filter(|_| role)
                        && !self.import_shm(index, attachment, direct, retain)
                    {
                        return;
                    }

                    let solid = buf.data::<SolidPixel>();

                    if let Some(pixel) = solid {
                        if role {
                            self.import_solid(index, pixel.0);
                        }

                        buf.release();
                    }

                    let s = &mut self.surfaces[index];

                    if imported || (role && (lease.is_some() || solid.is_some())) {
                        // A resampled image is still buffer-sized here; the
                        // geometry is refreshed after the resample.
                        if !s.scaling.resample {
                            s.refresh_geometry();
                        }

                        let (w, h) = (s.geometry_rect().w, s.geometry_rect().h);

                        // A commit can arrive before we flush the first floating configure.
                        // Take the preferred size only after sending and acknowledging it.
                        if s.prefer_size
                            && matches!(s.configured, Some((0, 0, _, _)))
                            && s.resize_serial.is_none()
                            && self.model.floating(s.id)
                        {
                            if let Some(r) = self.model.rect(s.id) {
                                let rect = s.limits.centered(
                                    (r.x + r.w / 2, r.y + r.h / 2),
                                    (w, h),
                                    s.border_width(),
                                );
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
                            s.settings = self.window.resolve(&self.apps, s.window());
                            s.set_outline(self.outline);
                            s.map_generation += 1;
                            s.mapped = true;
                            mapped_layer = s.layer_exclusive();
                            s.log_first_map(&mut self.mapping_log);
                            map_change = true;

                            if s.top.is_some() || (s.xwindow.is_some() && !s.xfloating) {
                                s.map_window(&mut self.model, &self.apps, bounds, &mut self.trace);
                            }

                            if (s.top.is_some() || (s.xwindow.is_some() && !s.xoverride))
                                && !s.traced_map
                            {
                                self.trace.push(Event::Number("map", s.id.into()));
                                s.traced_map = true;
                                opened = Some(s.id);
                            }
                        }
                    }
                }
                None => {
                    map_change |= self.unmap_surface(index);
                }
            }
        }

        self.finish_scaled_import(index);
        self.commit_drag_icon(index);

        if self.surfaces[index].refresh_geometry()
            && let Some(rect) = self.surfaces[index].rect
        {
            self.dirty.add(rect);
        }

        if self.surfaces[index].held.is_none() {
            let surface = &self.surfaces[index];
            let needs_color_pixels = (surface.captured || self.output_color.is_some())
                && *surface.current_color() != stilra_color::ColorDescription::default();

            if color_changed || needs_color_pixels {
                crate::gpu::dmabuf::refresh_color(self, index);
            }

            crate::render::hdr_surface::import(self, index);
        }

        self.update_outline_corners(index);
        self.damage_committed_surface(index);

        self.damage_padding(index);
        self.capture_commit(index);
        let s = &mut self.surfaces[index];
        s.commit_feedback(&mut self.trace);

        if let Some(gpu) = &mut self.gpu {
            gpu.damage(s);
        }

        s.committed_callbacks = s.callbacks.len();
        s.damage.clear();
        let effect_change = old_format.0 != s.alpha
            || blur_changed
            || alpha_changed
            || s.force_opaque && (old_format.1, old_format.2) != (s.image_w, s.image_h);
        let id = s.id;
        let limits = s.limits;
        let border = s.border_width();

        if became_fixed && s.mapped && !self.model.floating(id) {
            self.set_floating(id, true, None);
        }

        if limits_changed
            && self.model.floating(id)
            && let Some(r) = self.model.rect(id)
        {
            let rect = limits.centered(
                (r.x + r.w / 2, r.y + r.h / 2),
                (r.w - 2 * border, r.h - 2 * border),
                border,
            );

            if rect != r {
                self.model.place(id, rect);
                map_change = true;
            }
        }

        // A floating window's tile follows the size the client committed.
        let s = &self.surfaces[index];

        if let (Some(tile), Some(wanted)) = (s.rect, self.model.rect(id))
            && self.model.floating(id)
            && s.tile(wanted, true, s.border) != tile
        {
            map_change = true;
        }

        if effect_change && !map_change {
            self.resolve_effects();
        }

        if (blur_changed || alpha_changed)
            && let Some(rect) = self.surfaces[index].rect
        {
            // A new region changes what lies under it and what blurs above it.
            self.dirty.add(rect);
            self.backdrop.damage(id, rect, &mut self.dirty);
        }

        if let Some(id) = opened {
            self.panel
                .launch_surface_mapped(id, self.surfaces[index].app_id.as_deref());
        }

        if map_change {
            self.arrange_after_commit(mapped_layer);
        } else if self.surfaces[index].ime_popup.is_some() {
            self.position_input_popups();
        }

        if let Some(id) = opened {
            self.animate_open(id);
        }
    }
}
