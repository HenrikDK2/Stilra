//! Per-event cleanup of dead clients, surfaces and their derived state.

use super::*;
use crate::profile::storage::Change;

impl State {
    pub(crate) fn note_resource_loss(&mut self) {
        self.resource_destroyed = true;
    }

    pub(crate) fn dispatch_clients(
        &mut self,
        display: &mut wayland_server::Display<Self>,
    ) -> std::io::Result<()> {
        let count = self.batch_motion(|state| display.dispatch_clients(state))?;
        // Nonempty dispatch drains destruction callbacks, including disconnected
        // clients. Empty polls can leave server-side destroys queued.
        let lost = std::mem::take(&mut self.resource_destroyed);
        let scan = lost || (count == 0 && self.tracked_scan_due());
        self.cleanup_resources(scan);
        Ok(())
    }

    /// Calls inside request handlers may precede destruction callbacks.
    pub fn cleanup(&mut self) {
        self.cleanup_resources(true);
    }

    fn cleanup_resources(&mut self, check_tracked: bool) {
        self.color_protocol.cleanup();
        self.idle.cleanup();
        // opt-switch: owner=lead since=2026-12-16
        if !(stilra_sys::opt!("wm-cleanup-skip-empty") && self.consents_empty()) {
            self.forget_dead_consents();
        } else {
            stilra_sys::opt_active!("wm-cleanup-skip-empty");
        }
        self.clipboard_cleanup(false);
        self.refresh_virtual_input(crate::handlers::VirtualRefresh::Disconnected);
        self.cursor_cleanup();
        self.activation_cleanup();
        // opt-switch: owner=lead since=2026-12-16
        if !(stilra_sys::opt!("wm-cleanup-skip-empty") && self.foreign_links_empty()) {
            self.cleanup_foreign_links();
        } else {
            stilra_sys::opt_active!("wm-cleanup-skip-empty");
        }

        // The seat, outputs and surfaces all belong to one display.
        let handle = self.surfaces.first().and_then(|s| s.obj.handle().upgrade());

        if check_tracked && let Some(display) = &handle {
            let alive = |id| display.object_info(id).is_ok();
            self.seat.keyboards.retain(|k| alive(k.object.id()));
            self.wl_outputs.retain(|o| alive(o.id()));
            self.seat.pointers.retain(|p| alive(p.id()));
        } else if handle.is_none() {
            // Clients may bind these globals before creating any surfaces.
            self.seat.keyboards.retain(|k| k.object.is_alive());
            self.wl_outputs.retain(Resource::is_alive);
            self.seat.pointers.retain(Resource::is_alive);
        }

        self.cleanup_touch();
        self.seat.handlers.tablets.cleanup();

        let mut gone = false;
        let mut has_alpha = false;

        for index in 0..self.surfaces.len() {
            let surface = &self.surfaces[index];

            if handle
                .as_ref()
                .is_none_or(|h| surface.gone_on(h, check_tracked))
            {
                gone = true;

                // Take all closing snapshots before removing any windows.
                if surface.mapped {
                    self.animate_close(index);
                }
            } else {
                has_alpha |= surface.mapped && surface.alpha;
            }
        }

        let changed = gone && self.remove_matching_surfaces(Surface::gone);
        self.sweep_shm_copies();
        self.reap_dmabuf_imports();

        if !has_alpha && !self.row_scratch.is_empty() {
            self.row_scratch = PixelStorage::default();
        }

        self.cancel_unmapped_window_drag();
        self.cleanup_dnd();

        if changed {
            self.arrange()
        }
        self.cleanup_pointer_grab();
    }

    /// The client may immediately reuse this wl_surface in the same dispatch.
    /// The backend still considers the role live during its destroy request.
    pub(crate) fn destroy_subsurface(&mut self, surface: &WlSurface) {
        if self.remove_matching_surfaces(|s| &s.obj == surface) {
            self.invalidate_hit_cache();
            self.position_children();
        }
    }

    /// A role can die before its wl_surface. Only destroy callbacks and remove
    /// the surface itself when its object is also gone.
    fn remove_matching_surfaces(&mut self, retire: impl Fn(&Surface) -> bool) -> bool {
        let mut changed = false;
        let mut gone_ids = std::collections::HashSet::new();
        self.surfaces.retain_mut(|s| {
            if retire(s) {
                gone_ids.insert(s.id);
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

                s.cancel_map_timeout(&mut self.mapping_log);

                if let Some(gpu) = &mut self.render.gpu {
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
                        &mut self.seat.keyboards,
                        s.id,
                        &mut self.serial,
                        self.seat.mods,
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
                s.shm_source = None;
                s.discard_image();
                crate::profile::storage::backing(
                    s,
                    if alive {
                        Change::RoleLoss
                    } else {
                        Change::Destroy
                    },
                );
                s.popup = None;
                s.ime_popup = None;
                self.dma_release.retire(s.detach_subsurface());

                if let Some(r) = &mut s.representation {
                    r.discard_cache();
                }

                s.pass_combos.clear();
                crate::profile::remember_app_id(s.id, s.app_id.as_deref());
                s.app_id = None;
                s.tag = None;
                s.title.clear();
                s.xdg = None;
                s.top = None;
                s.layer = None;
                s.lock = None;
                s.parent_id = None;
                s.modal = false;
                s.stack = 0;

                return alive;
            }

            true
        });

        if !gone_ids.is_empty() {
            for s in &mut self.surfaces {
                if s.parent_id.is_some_and(|id| gone_ids.contains(&id)) {
                    s.parent_id = None;
                }
            }
        }

        changed
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;

    #[stilra_unit::test]
    fn output_bindings_can_outlive_all_surfaces() {
        let (display, mut state, _client) = crate::backend::kms::cursor_state();
        let handle = display.handle();
        let backend = handle.backend_handle();
        let client = state.surfaces[0].obj.client().unwrap();
        let output = client
            .create_resource::<WlOutput, _, State>(&handle, 1, 1)
            .unwrap();
        let removed_output = client
            .create_resource::<WlOutput, _, State>(&handle, 1, 1)
            .unwrap();
        state
            .wl_outputs
            .extend([output.clone(), removed_output.clone()]);

        backend
            .destroy_object::<State>(&removed_output.id())
            .unwrap();
        for surface in &state.surfaces {
            backend.destroy_object::<State>(&surface.obj.id()).unwrap();
        }
        state.cleanup();
        assert!(state.surfaces.is_empty());
        assert_eq!(state.wl_outputs.as_slice(), std::slice::from_ref(&output));

        state.cleanup();
        assert_eq!(state.wl_outputs.as_slice(), std::slice::from_ref(&output));
        backend.destroy_object::<State>(&output.id()).unwrap();
        state.cleanup();
        assert!(state.wl_outputs.is_empty());
    }

    #[stilra_unit::test]
    fn losing_a_role_keeps_the_surface_and_callbacks_until_object_destruction() {
        let (display, mut state, _client) = crate::backend::kms::cursor_state();
        let handle = display.handle();
        let surface = &mut state.surfaces[1];
        let object = surface.obj.clone();
        let callback = surface.callbacks[0].clone();
        let layer = object
            .client()
            .unwrap()
            .create_resource::<ZwlrLayerSurfaceV1, _, State>(&handle, 1, object.clone())
            .unwrap();
        surface.layer = Some(layer.clone());
        surface.mapped = true;
        surface.alpha = true;
        state.row_scratch = PixelStorage::new(64);

        state.cleanup();
        assert_eq!(state.row_scratch.len(), 64);
        assert!(state.surfaces[1].mapped);

        let backend = handle.backend_handle();
        backend.destroy_object::<State>(&layer.id()).unwrap();
        state.cleanup();
        assert!(state.row_scratch.is_empty());
        assert_eq!(state.surfaces.len(), 2);
        let survivor = &state.surfaces[1];
        assert_eq!(survivor.obj, object);
        assert!(!survivor.mapped);
        assert!(survivor.layer.is_none());
        assert_eq!(
            survivor.callbacks.as_slice(),
            std::slice::from_ref(&callback)
        );
        assert!(callback.is_alive());

        backend.destroy_object::<State>(&object.id()).unwrap();
        state.cleanup();
        assert_eq!(state.surfaces.len(), 1);
        assert!(!callback.is_alive());
        assert!(state.surfaces[0].callbacks[0].is_alive());
    }

    #[stilra_unit::test]
    fn null_attachment_and_role_loss_release_scaled_images() {
        use crate::handlers::staged::Update;
        for destroy_role in [false, true] {
            let (display, mut state, _client) = crate::backend::kms::cursor_state();
            let handle = display.handle();
            let surface = &mut state.surfaces[1];
            let client = surface.obj.client().unwrap();
            let layer = client
                .create_resource::<ZwlrLayerSurfaceV1, _, State>(&handle, 1, surface.obj.clone())
                .unwrap();
            surface.layer = Some(layer.clone());
            surface.scaling.pending.buffer_scale = 2;
            let buffer = client
                .create_resource::<WlBuffer, _, State>(
                    &handle,
                    1,
                    Buffer::test_shm(&client, 32, 24),
                )
                .unwrap();
            surface.pending = Update::Set(buffer.clone());
            state.apply_commit(1);
            let surface = &state.surfaces[1];
            assert!(surface.mapped);
            assert_eq!(
                surface.scaling.other.as_ref().unwrap().pixels.len(),
                32 * 24 * 4
            );

            state.surfaces[1].scaling.downscale.snapshot_buffer = Some((64, 48));
            if destroy_role {
                handle
                    .backend_handle()
                    .destroy_object::<State>(&layer.id())
                    .unwrap();
                state.cleanup();
            } else {
                state.surfaces[1].pending = Update::Clear;
                state.apply_commit(1);
            }

            let surface = &state.surfaces[1];
            assert!(!surface.mapped);
            assert!(
                surface.scaling.other.is_none(),
                "retained the previous buffer"
            );
            assert!(surface.scaling.gpu_pixels.is_none());
            assert!(surface.scaling.placement.is_none());
            assert!(surface.scaling.downscale.snapshot_buffer.is_none());
            assert!(surface.pixels.is_empty());
            assert_eq!(surface.scaling.current.buffer_scale, 2);

            if !destroy_role {
                state.surfaces[1].pending = Update::Set(buffer);
                state.apply_commit(1);
                let surface = &state.surfaces[1];
                assert!(surface.mapped);
                assert_eq!((surface.image_w, surface.image_h), (16, 12));
            }
        }
    }
}
