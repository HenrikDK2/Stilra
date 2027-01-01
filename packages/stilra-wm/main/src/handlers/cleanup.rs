//! Per-event cleanup of dead clients, surfaces and their derived state.

use crate::capture::consent::ConsentState as _;
use crate::commit::dmabuf::fence::DmabufFenceSurfaceOps as _;
use crate::commit::shm_copy::ShmCopyStateOps as _;
use crate::commit::subsurfaces::cache::SubsurfacesCacheSurfaceOps as _;
use crate::diagnostics::mapping::MappingSurface as _;
use crate::drag::DragState as _;
use crate::handlers::selection::data_device::DataDeviceState as _;
use crate::handlers::selection::dnd::DndState as _;
use crate::handlers::shell::activation::ActivationState as _;
use crate::handlers::shell::xdg_foreign::ForeignLinkState as _;
use crate::input::input_devices::touch::TouchState as _;
use crate::input::pointer::coalesce::CoalesceState as _;
use crate::input::pointer::grab::PointerGrabState as _;
use crate::input::virtual_input::VirtualInputState as _;
use crate::profile::storage::Change;
use crate::render::animation::hooks::close::HooksCloseState as _;
use crate::render::gpu::GpuFramePlan;
use crate::render::presentation::PresentationSurface as _;
use crate::state::contracts::SeatCursorShapeState as _;
use crate::state::{PixelStorage, State, Surface};
use crate::window_management::arrange::ArrangeState as _;
use crate::window_management::lifecycle::LifecycleSurface as _;
use crate::window_management::window::WindowSurface as _;
use quiet::LifecycleQuietState;
use std::collections::HashMap;
use wayland_server::Resource;
use wm_state::BufferImports;
use wm_surface_model::roles::Dialog;

pub(crate) mod quiet;

/// Free places the surface list keeps when it shrinks. A place takes 5 KiB.
const FREE_SURFACES: usize = 16;

/// Lifecycle cleanup behaviour of the compositor.
pub trait LifecycleCleanupState: Sized {
    fn note_resource_loss(&mut self);
    fn note_callback_request(&mut self);
    fn dispatch_clients(
        &mut self,
        display: &mut wayland_server::Display<Self>,
    ) -> std::io::Result<()>;
    /// Calls inside request handlers may precede destruction callbacks.
    fn cleanup(&mut self);
    /// O(1) housekeeping for empty client polls or pure callback-only dispatches
    /// when no resources died and no disconnect or periodic liveness scan is due.
    fn cleanup_quiet(&mut self);
    fn cleanup_resources(&mut self, check_tracked: bool);
    /// A role can die before its wl_surface. Only destroy callbacks and remove
    /// the surface itself when its object is also gone.
    fn remove_matching_surfaces(&mut self, retire: impl Fn(&Surface) -> bool) -> bool;
}

impl LifecycleCleanupState for State {
    #[inline]
    fn note_resource_loss(&mut self) {
        self.cleanup.destroyed = true;
    }

    #[inline]
    fn note_callback_request(&mut self) {
        self.cleanup.callback_requests += 1;
    }

    fn dispatch_clients(
        &mut self,
        display: &mut wayland_server::Display<Self>,
    ) -> std::io::Result<()> {
        self.cleanup.callback_requests = 0;
        self.cleanup.callbacks_only = false;
        let disconnects = quiet::disconnect_count();
        let count = self.batch_motion(|state| display.dispatch_clients(state))?;
        let callback_requests = std::mem::take(&mut self.cleanup.callback_requests);
        // Nonempty dispatch drains destruction callbacks, including disconnected
        // clients. Empty polls can leave server-side destroys queued.
        let lost = std::mem::take(&mut self.cleanup.destroyed);
        if count > 0 || lost {
            stilra_sys::event::note_work();
        }

        let disconnected = quiet::disconnect_count() != disconnects;
        let scan = lost || disconnected || (count == 0 && self.tracked_scan_due());
        let pure_callbacks = count > 0 && callback_requests == count && !scan;
        self.cleanup.callbacks_only = pure_callbacks;

        if (count == 0 || pure_callbacks) && !scan {
            self.cleanup_quiet();
            return Ok(());
        }

        self.cleanup_resources(scan);
        Ok(())
    }

    #[inline]
    fn cleanup(&mut self) {
        self.cleanup_resources(true);
    }

    fn cleanup_quiet(&mut self) {
        if self.displays.color.flush_pending_done() {
            self.pointer.motion.note_client_event();
        }

        self.activation_cleanup();
        self.sweep_shm_copies();
        self.reap_dmabuf_imports();
        self.cancel_unmapped_window_drag();
        self.cleanup_dnd();
        self.cleanup_pointer_grab();
    }

    fn cleanup_resources(&mut self, check_tracked: bool) {
        if check_tracked {
            self.displays.color.cleanup();
            self.session.idle.cleanup();
        } else if self.displays.color.flush_pending_done() {
            self.pointer.motion.note_client_event();
        }

        if !self.consents_empty() {
            self.forget_dead_consents();
        }

        if check_tracked {
            self.clipboard_cleanup(false);
        }

        self.refresh_virtual_input(crate::input::ownership::Refresh::Disconnected);

        if check_tracked {
            self.cursor_cleanup();
        }

        self.activation_cleanup();
        if !self.foreign_links_empty() {
            self.cleanup_foreign_links();
        }

        let mut changed = false;
        let mut has_alpha = false;

        if check_tracked {
            // The seat, outputs and surfaces all belong to one display.
            let handle = self.surfaces.first().and_then(|s| s.obj.handle().upgrade());

            if let Some(display) = &handle {
                let alive = |id| display.object_info(id).is_ok();
                self.seat.keyboards.retain(|k| alive(k.object.id()));
                self.displays.wl.retain(|o| alive(o.id()));
                self.seat.pointers.retain(|p| alive(p.id()));
            } else {
                // Clients may bind these globals before creating any surfaces.
                self.seat.keyboards.retain(|k| k.object.is_alive());
                self.displays.wl.retain(Resource::is_alive);
                self.seat.pointers.retain(Resource::is_alive);
            }

            self.cleanup_touch();
            self.seat.handlers.tablets.cleanup();

            let mut gone = false;

            for index in 0..self.surfaces.len() {
                let surface = &self.surfaces[index];

                if handle.as_ref().is_none_or(|h| surface.gone_on(h)) {
                    gone = true;

                    // Take all closing snapshots before removing any windows.
                    if surface.mapped {
                        self.animate_close(index);
                    }
                } else {
                    has_alpha |= surface.mapped && surface.image.alpha;
                }
            }

            if gone {
                stilra_sys::event::note_work();
                changed = self.remove_matching_surfaces(Surface::gone);
            }
        } else {
            self.seat.handlers.tablets.cleanup();
            if !self.shm.row_scratch.is_empty() {
                has_alpha = self.surfaces.iter().any(|s| s.mapped && s.image.alpha);
            }
        }

        self.sweep_shm_copies();
        self.reap_dmabuf_imports();

        if !has_alpha && !self.shm.row_scratch.is_empty() {
            self.shm.row_scratch = PixelStorage::default();
            self.shm.row_scratch_used = false;
        }

        self.cancel_unmapped_window_drag();
        self.cleanup_dnd();

        if changed {
            self.arrange()
        }

        self.cleanup_pointer_grab();
    }

    fn remove_matching_surfaces(&mut self, retire: impl Fn(&Surface) -> bool) -> bool {
        let mut changed = false;
        // Every removed surface with the parent its child windows take over.
        let mut gone = HashMap::new();
        self.surfaces.retain_mut(|s| {
            if retire(s) {
                gone.insert(s.id, s.window.parent_id);
                let alive = s.obj.is_alive();

                if !alive
                    && !s.frames.callbacks.is_empty()
                    && let Some(handle) = s.obj.handle().upgrade()
                {
                    for callback in s.frames.callbacks.drain(..) {
                        // The client may outlive its surface and still own these IDs.
                        let _ = handle.destroy_object::<Self>(&callback.id());
                    }
                }

                s.cancel_map_timeout(&mut self.diagnostics.mapping);

                if let Some(gpu) = &mut self.render.gpu {
                    gpu.forget(s.id);
                }

                s.destroy_feedback(&mut self.trace);
                self.shell.icons.forget(s.id, &mut self.trace);
                let monitor = s.output.filter(|&id| self.views.keeps(id));
                let releases = &mut self.sync.release;
                releases.with(monitor, |releases| s.retire_dma(releases, &mut self.trace));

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

                s.configures.sent = None;
                s.configures.next = None;
                s.image.committed = false;
                s.image.w = 0;
                s.image.h = 0;
                s.content.pending = None;
                s.content.committed = None;
                s.content.pixels = None;
                s.image.hdr = None;
                s.held = None;
                s.image.upload.source = None;
                s.discard_image();
                crate::profile::storage::backing(
                    s,
                    if alive {
                        Change::RoleLoss
                    } else {
                        Change::Destroy
                    },
                );
                s.popups.xdg = None;
                s.popups.input_method = None;
                let releases = &mut self.sync.release;
                releases.with(monitor, |releases| releases.retire(s.detach_subsurface()));

                if let Some(r) = &mut s.hints.representation {
                    r.discard_cache();
                }

                s.window.pass_combos.clear();
                crate::profile::remember_app_id(s.id, s.window.app_id.as_deref());
                s.window.app_id = None;
                s.window.tag = None;
                s.window.title.clear();
                s.xdg = None;
                s.window.toplevel = None;
                s.layer_shell.role = None;
                s.lock = None;
                s.window.parent_id = None;
                s.window.dialog = Dialog::None;
                s.order.layer = 0;

                return alive;
            }

            true
        });

        if !gone.is_empty() {
            // A burst of windows and popups must not hold its room for the whole session.
            let room = self.surfaces.len() + FREE_SURFACES;

            if self.surfaces.capacity() > 2 * room {
                self.surfaces.shrink_to(room);
            }

            for s in &mut self.surfaces {
                // Bounded: X11 windows name their own parents, so removed ones can form a cycle.
                for _ in 0..gone.len() {
                    match s.window.parent_id.and_then(|id| gone.get(&id)) {
                        Some(parent) => s.window.parent_id = *parent,
                        None => break,
                    }
                }

                s.window.parent_id = s.window.parent_id.filter(|id| !gone.contains_key(id));
            }
        }

        changed
    }
}

#[cfg(feature = "unit-tests")]
mod lifecycle_tests;
#[cfg(feature = "unit-tests")]
mod tests;
