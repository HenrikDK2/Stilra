//! Per-event cleanup of dead clients, surfaces and their derived state.

use super::*;

impl State {
    pub fn cleanup(&mut self) {
        self.color_protocol.cleanup();
        self.forget_dead_consents();
        self.clipboard_cleanup();
        self.cursor_cleanup();
        self.activation_cleanup();
        self.foreign_links.prune();
        self.seat.keyboards.retain(|k| k.object.is_alive());
        self.wl_outputs.retain(Resource::is_alive);
        self.seat.pointers.retain(Resource::is_alive);
        self.cleanup_touch();
        self.seat.tablets.cleanup();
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

        self.sweep_shm_copies();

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
