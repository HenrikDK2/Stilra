mod cleanup;
pub(crate) mod quiet;

use super::*;

/// Largest buffer side a surface tracks damage for, as for resampled buffers.
const SURFACE_DAMAGE_SIDE: i32 = 8192;

impl State {
    /// The client may immediately reuse this wl_surface in the same dispatch.
    /// The backend still considers the role live during its destroy request.
    pub(crate) fn destroy_subsurface(&mut self, surface: &WlSurface) {
        if self.remove_matching_surfaces(|s| &s.obj == surface) {
            self.invalidate_hit_cache();
            self.position_children();
        }
    }

    #[expect(clippy::too_many_lines, reason = "one line per Surface field")]
    pub fn new_surface(&mut self, obj: WlSurface) {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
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
            picker_focus_serial: 0,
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
            x: crate::xwayland::XSurface {
                client: xclient,
                ..Default::default()
            },
            xpending: None,
            xrole: false,
            blur: Default::default(),
            backdrop: Default::default(),
            opaque: Default::default(),
            pending_opaque: None,
            input_region: None,
            pending_input_region: InputRegionUpdate::Preserve,
            settings: self.window,
            effects: Default::default(),
            force_opaque: false,
            popup: None,
            pending_popup: None,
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
            lift: 0,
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
            profile_lazy_gate: 0,
            profile_viewport_damage: None,
            profile_oversized: std::cell::Cell::new((0, 0)),
            traced_map: false,
            rect: None,
            visual: None,
            active: false,
            border: false,
            tiled_outline: false,
            outline_corners: Default::default(),
            corner_key: None,
            outline: self.outline,
            border_color: self.outline.inactive,
            marked: false,
            handle_style: self.render.anim.indicator.machine.config.style
                == wm_core::config::IndicatorStyle::Handle,
            handle_color: [0; 4],
            pending: Default::default(),
            pending_dirty: true,
            presentation: Default::default(),
            timing: Default::default(),
            callbacks: Vec::with_capacity(4),
            output: None,
            submitted_callbacks: 0,
            vblank_callbacks: 0,
            completed_callbacks: 0,
            committed_callbacks: 0,
            captured: false,
            // Buffer pixels: a strip taller than the output must keep its rows past the output.
            damage: Damage::new(SURFACE_DAMAGE_SIDE, SURFACE_DAMAGE_SIDE),
            pixels: PixelStorage::default(),
            lazy: false,
            pixels_lost: false,
            resend_configure: false,
            shm_source: None,
            rows: Default::default(),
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
            suspended: false,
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
        self.x.windows_changed = true;

        Some(client.id())
    }

    /// Whether `obj` already holds a live role; `prepare` must not run then,
    /// since it resets the pixels of a mapped surface.
    pub fn role_taken(&mut self, obj: &WlSurface) -> bool {
        self.cleanup();

        self.surface_mut(obj).is_some_and(|surface| {
            surface.has_role()
                || surface.x.window.is_some()
                || surface
                    .pending_popup
                    .as_ref()
                    .is_some_and(Resource::is_alive)
        })
    }

    /// Resets `obj` for a new role after dropping what its last one left behind.
    pub fn prepare(&mut self, obj: &WlSurface) -> Option<&mut Surface> {
        self.cleanup();
        self.reset_for_role(obj)
    }

    /// `prepare` for a handler that just asked `role_taken`, which cleaned up already.
    pub(crate) fn reset_for_role(&mut self, obj: &WlSurface) -> Option<&mut Surface> {
        self.foreign_links.forget_child(obj);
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
        surface.discard_image();
        surface.pixels_lost = false;

        Some(surface)
    }

    /// Applies a null buffer commit. Returns whether a mapped surface was unmapped.
    pub(super) fn unmap_surface(&mut self, index: usize) -> bool {
        if self.surfaces[index].mapped {
            self.animate_close(index);
        }

        // If no snapshot read the texture, release its pending uploads now.
        if self.surfaces[index].lazy {
            self.drop_lazy(index);
        }

        let s = &mut self.surfaces[index];
        s.discard_image();

        if !s.mapped {
            return false;
        }

        crate::input::release_window(
            &mut self.seat.keyboards,
            s.id,
            &mut self.serial,
            self.seat.mods,
            self.focused.as_ref(),
            &mut self.trace,
        );
        s.mapped = false;
        if let Some(old) = s.rect.take() {
            self.dirty.add(old);
        }
        self.motion_out.invalidate_hit_cache();
        crate::profile::storage::backing(s, crate::profile::storage::Change::Detach);
        s.x.transient_minimized = false;

        if s.layer.is_some() {
            s.pending_layer = layers::LayerLayout {
                stack: s.initial_layer,
                ..Default::default()
            };
            s.layer_layout = s.pending_layer;
            s.stack = s.initial_layer;
        }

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
}

impl Surface {
    /// After any close snapshot has taken its pixels, forget both the displayed
    /// image and its scaling sources. Viewport requests belong to the surface.
    fn discard_image(&mut self) {
        if !self.pixels.is_empty() {
            self.pixels = PixelStorage::default();
        }
        self.lazy = false;
        self.solid_rows = Vec::new();
        self.scaling.other = None;
        self.scaling.gpu_pixels = None;
        self.scaling.placement = None;
        self.scaling.downscale = Default::default();
        self.scaling.resample = false;
    }
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn unmap_surface_clears_floating_rect_and_marks_dirty() {
    let mut scene = crate::testing::scene::Scene::new(1);
    let idx = scene.surface(0, 4);
    let rect = Rect::new(10, 20, 100, 80);
    scene.state.surfaces[idx].mapped = true;
    scene.state.surfaces[idx].x.floating = true;
    scene.state.surfaces[idx].rect = Some(rect);
    scene.state.dirty.clear();

    assert!(scene.state.unmap_surface(idx));
    assert!(scene.state.surfaces[idx].rect.is_none());
    assert!(!scene.state.dirty.is_empty());
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn cleanup_clears_dangling_parent_id_when_parent_surface_dies() {
    let mut scene = crate::testing::scene::Scene::new(2);
    let parent = scene.surface(0, 4);
    let child = scene.surface(1, 4);
    let parent_id = scene.state.surfaces[parent].id;
    let child_id = scene.state.surfaces[child].id;
    scene.state.surfaces[child].parent_id = Some(parent_id);

    scene.display.handle().backend_handle().kill_client(
        scene.clients[0].0.id(),
        wayland_server::backend::DisconnectReason::ConnectionClosed,
    );
    scene.display.dispatch_clients(&mut scene.state).unwrap();
    scene.state.cleanup();

    let survivor = scene
        .state
        .surfaces
        .iter()
        .find(|s| s.id == child_id)
        .unwrap();
    assert_eq!(survivor.parent_id, None);
}
