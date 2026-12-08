use super::*;

impl State {
    #[expect(clippy::too_many_lines, reason = "one line per Surface field")]
    pub fn new_surface(&mut self, obj: WlSurface) {
        let id = self.next_id;
        self.next_id += 1;
        self.child_queue.reserve(self.surfaces.len() + 1);
        let xclient = self.track_xclient(&obj);
        let decoration_scale = self.focused_output_scale();

        let scale = if xclient.is_some() {
            self.xscale()
        } else {
            decoration_scale
        };

        self.surfaces.push(Surface {
            log: Default::default(),
            dma: Default::default(),
            map_generation: 0,
            color: None,
            sync: None,
            tearing: Default::default(),
            alpha_modifier: crate::handlers::staged::Staged::new(
                crate::handlers::alpha_modifier::OPAQUE,
            ),
            content_type: crate::handlers::staged::Staged::new(Default::default()),
            scaling: Default::default(),
            representation: None,
            held: None,
            has_committed_buffer: false,
            xclient,
            xwindow: None,
            xserial: None,
            xpending: None,
            xrole: false,
            xfloating: false,
            xtransient_minimized: false,
            xoverride: false,
            xextents: None,
            xowner: 0,
            xpid: 0,
            xpressed: [0; 4],
            blur: Default::default(),
            opaque: Default::default(),
            pending_opaque: None,
            input_region: None,
            pending_input_region: InputRegionUpdate::Preserve,
            settings: self.window,
            effects: Default::default(),
            force_opaque: false,
            popup: None,
            ime_popup: None,
            sub: None,
            obj,
            id,
            xdg: None,
            limits: Default::default(),
            pending_limits: Default::default(),
            initial_float: None,
            anchor_buffer: (false, false),
            stack_root: None,
            parent_id: None,
            modal: false,
            ever_floated: false,
            resize_serial: None,
            prefer_size: false,
            app_id: None,
            tag: None,
            title: String::new(),
            pass_combos: Vec::new(),
            top: None,
            layer: None,
            lock: None,
            layer_namespace: String::new(),
            initial_layer: 0,
            layer_layout: Default::default(),
            pending_layer: Default::default(),
            layer_bounds: Rect::default(),
            layer_output: 0,
            scale,
            decoration_scale,
            entered: 0,
            stack: 0,
            drag_icon: false,
            drag_offset: (0, 0),
            pending_drag_offset: None,
            mapped: false,
            commit_generation: 0,
            profile_received_ns: 0,
            traced_map: false,
            rect: None,
            visual: None,
            active: false,
            border: false,
            tiled_outline: false,
            outline_corners: Default::default(),
            outline: self.outline,
            border_color: self.outline.inactive,
            marked: false,
            handle_style: false,
            handle_color: [0; 4],
            pending: Default::default(),
            presentation: Default::default(),
            timing: Default::default(),
            callbacks: Vec::with_capacity(4),
            output: None,
            callback_head: 0,
            submitted_callbacks: 0,
            vblank_callbacks: 0,
            completed_callbacks: 0,
            committed_callbacks: 0,
            captured: false,
            damage: Damage::new(self.w, self.h),
            pixels: PixelStorage::default(),
            lazy: false,
            pixels_lost: false,
            ten_bit: false,
            hdr: None,
            solid_rows: vec![],
            image_w: 0,
            image_h: 0,
            solid_pixel: None,
            cursor_pixels: None,
            pending_geometry: None,
            window_geometry: None,
            geometry: None,
            alpha: false,
            configured: None,
            next_configure: None,
            size: SizeSync::default(),
        });

        // Clients draw their first buffer at the focused output's scale.
        if let Some(surface) = self.surfaces.last() {
            surface.send_preferred_scale();
        }
    }

    fn track_xclient(&mut self, obj: &WlSurface) -> Option<wayland_server::backend::ClientId> {
        let client = obj
            .client()
            .filter(|client| client.get_data::<crate::xwayland::Peer>().is_some())?;
        self.xwindows_changed = true;

        Some(client.id())
    }

    pub fn prepare(&mut self, obj: &WlSurface) -> Option<&mut Surface> {
        self.cleanup();
        self.model.reserve(self.surfaces.len());
        let surface = self.surface_mut(obj)?;
        surface.limits = Default::default();
        surface.pending_limits = Default::default();
        surface.initial_float = None;
        surface.anchor_buffer = (false, false);
        surface.resize_serial = None;
        surface.parent_id = None;
        surface.modal = false;
        surface.ever_floated = false;
        surface.prefer_size = false;
        surface.traced_map = false;
        surface.configured = None;
        surface.next_configure = None;
        surface.hdr = None;
        surface.pixels = PixelStorage::default();
        surface.lazy = false;
        surface.pixels_lost = false;
        surface.solid_rows = Vec::new();

        Some(surface)
    }

    /// Applies a null buffer commit. Returns whether a mapped surface was unmapped.
    pub(super) fn unmap_surface(&mut self, index: usize) -> bool {
        let s = &mut self.surfaces[index];

        if !s.mapped {
            return false;
        }

        self.animate_close(index);
        let s = &mut self.surfaces[index];
        crate::input::release_window(
            &mut self.keyboards,
            s.id,
            &mut self.serial,
            self.mods,
            self.focused.as_ref(),
            &mut self.trace,
        );
        s.mapped = false;
        s.xtransient_minimized = false;

        if s.layer.is_some() {
            s.pending_layer = layers::LayerLayout {
                stack: s.initial_layer,
                ..Default::default()
            };
            s.layer_layout = s.pending_layer;
            s.stack = s.initial_layer;
        }

        s.pixels = PixelStorage::default();
        s.lazy = false;
        s.solid_rows = Vec::new();
        self.model.remove(s.id);
        s.resize_serial = None;
        s.ever_floated = false;
        s.prefer_size = false;
        s.configured = None;
        s.next_configure = None;

        let id = s.id;
        self.cancel_window_drag(id);

        true
    }

    pub fn cleanup(&mut self) {
        self.color_protocol.cleanup();
        self.forget_dead_consents();
        self.clipboard_cleanup();
        self.cursor_cleanup();
        self.activation_cleanup();
        self.foreign_links.prune();
        self.keyboards.retain(|k| k.object.is_alive());
        self.wl_outputs.retain(Resource::is_alive);
        self.pointers.retain(Resource::is_alive);
        self.cleanup_touch();
        self.tablets.cleanup();
        let mut changed = false;
        let mut has_alpha = false;

        // A destroyed window leaves a snapshot that animates after the client is gone.
        for index in 0..self.surfaces.len() {
            if self.surfaces[index].mapped && self.surfaces[index].gone() {
                self.animate_close(index);
            }
        }

        self.surfaces.retain_mut(|s| {
            let alive = s.obj.is_alive();

            if !alive
                && !s.callbacks.is_empty()
                && let Some(handle) = s.obj.handle().upgrade()
            {
                for callback in s.callbacks.drain(..) {
                    // The client may outlive its surface and still own these IDs.
                    let _ = handle.destroy_object::<Self>(&callback.id());
                }
            }

            if s.gone() {
                s.cancel_map_timeout(&mut self.mapping_log);

                if let Some(gpu) = &mut self.gpu {
                    gpu.forget(s.id);
                }

                s.destroy_feedback(&mut self.trace);
                self.toplevel_icons.forget(s.id, &mut self.trace);
                s.dma.retire(&mut self.dma_release, s.id, &mut self.trace);

                if s.mapped {
                    self.model.remove(s.id);

                    if let Some(r) = s.rect.take() {
                        self.dirty.add(r)
                    }

                    changed = true;
                    crate::input::release_window(
                        &mut self.keyboards,
                        s.id,
                        &mut self.serial,
                        self.mods,
                        self.focused.as_ref(),
                        &mut self.trace,
                    );
                    s.mapped = false;
                }

                s.configured = None;
                s.next_configure = None;
                s.has_committed_buffer = false;
                s.image_w = 0;
                s.image_h = 0;
                s.pending_geometry = None;
                s.window_geometry = None;
                s.geometry = None;
                s.hdr = None;
                s.held = None;
                s.pixels = PixelStorage::default();
                s.lazy = false;
                s.solid_rows = Vec::new();
                s.popup = None;
                s.ime_popup = None;
                s.sub = None;

                if let Some(r) = &mut s.representation {
                    r.discard_cache();
                }

                s.pass_combos.clear();
                crate::profile::remember_app_id(s.id, s.app_id.as_deref());
                s.app_id = None;
                s.tag = None;
                s.title.clear();
                s.top = None;
                s.layer = None;
                s.lock = None;
                s.stack = 0;
            }

            has_alpha |= alive && s.mapped && s.alpha;
            alive
        });

        if !has_alpha && !self.row_scratch.is_empty() {
            self.row_scratch = PixelStorage::default();
        }

        self.cancel_unmapped_window_drag();

        if changed {
            self.arrange()
        }

        // A hidden or destroyed surface may never reach backend composition.
        if let Some((id, _)) = &self.first_buffer
            && !self
                .surfaces
                .iter()
                .any(|surface| surface.id == *id && surface.rect.is_some())
        {
            self.import_first_buffer(false);
        }
    }
}
