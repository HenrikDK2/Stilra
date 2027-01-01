use crate::input::pointer::hit::PointerHitState as _;
use crate::output::output_scale::OutputScaleState as _;
use crate::{
    commit::lazy_leave::LazyLeaveStateOps as _,
    drag::DragState as _,
    render::animation::hooks::close::HooksCloseState as _,
    state::place::PlaceState as _,
    state::{
        access::AccessState as _,
        lifecycle::cleanup::LifecycleCleanupState as _,
        surface_scale::{SurfaceScaleState as _, SurfaceScaleSurface as _},
        window::WindowSurface as _,
    },
};
pub(crate) mod cleanup;
pub(crate) mod quiet;

use super::*;

/// Largest buffer side a surface tracks damage for, as for resampled buffers.
const SURFACE_DAMAGE_SIDE: i32 = 8192;

/// Lifecycle behaviour of the compositor.
pub trait LifecycleState {
    /// The client may immediately reuse this wl_surface in the same dispatch.
    /// The backend still considers the role live during its destroy request.
    fn destroy_subsurface(&mut self, surface: &WlSurface);
    fn new_surface(&mut self, obj: WlSurface);
    fn track_xclient(&mut self, obj: &WlSurface) -> Option<wayland_server::backend::ClientId>;
    /// Whether `obj` already holds a live role; `prepare` must not run then,
    /// since it resets the pixels of a mapped surface.
    fn role_taken(&mut self, obj: &WlSurface) -> bool;
    /// Resets `obj` for a new role after dropping what its last one left behind.
    fn prepare(&mut self, obj: &WlSurface) -> Option<&mut Surface>;
    /// `prepare` for a handler that just asked `role_taken`, which cleaned up already.
    fn reset_for_role(&mut self, obj: &WlSurface) -> Option<&mut Surface>;
    /// Applies a null buffer commit. Returns whether a mapped surface was unmapped.
    fn unmap_surface(&mut self, index: usize) -> bool;
}

impl LifecycleState for State {
    fn destroy_subsurface(&mut self, surface: &WlSurface) {
        if self.remove_matching_surfaces(|s| &s.obj == surface) {
            self.invalidate_hit_cache();
            self.position_children();
        }
    }

    fn new_surface(&mut self, obj: WlSurface) {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.scratch.children.reserve(self.surfaces.len() + 1);
        let xclient = self.track_xclient(&obj);
        let decoration_scale = self.focused_output_scale();

        let scale = if xclient.is_some() {
            self.xscale()
        } else {
            decoration_scale
        };

        self.surfaces.push(Surface {
            trace: Default::default(),
            dma: Default::default(),
            held: None,
            hints: Default::default(),
            scaling: Default::default(),
            sync: None,
            x: crate::xwayland::XSurface {
                client: xclient,
                ..Default::default()
            },
            xwayland: Default::default(),
            material: Material {
                settings: self.style.effects,
                ..Default::default()
            },
            regions: Default::default(),
            popups: Default::default(),
            sub: None,
            obj,
            id,
            xdg: None,
            window: Default::default(),
            layer_shell: Default::default(),
            lock: None,
            drag: Default::default(),
            scale,
            entered: 0,
            last_output: None,
            output: None,
            order: Default::default(),
            mapped: false,
            map_generation: 0,
            commit_generation: 0,
            rect: None,
            visual: None,
            active: false,
            decoration: Decoration {
                border: false,
                tiled_outline: false,
                corners: Default::default(),
                corner_key: None,
                outline: self.style.outline,
                border_color: self.style.outline.inactive,
                indicator: FocusIndicator {
                    marked: false,
                    handle: self.render.anim.indicator.machine.config.style
                        == wm_core::config::IndicatorStyle::Handle,
                    handle_color: [0; 4],
                },
                scale: decoration_scale,
            },
            staged: Default::default(),
            frames: Default::default(),
            // Buffer pixels: a strip taller than the output must keep its rows past the output.
            damage: Damage::new(SURFACE_DAMAGE_SIDE, SURFACE_DAMAGE_SIDE),
            image: Default::default(),
            content: Default::default(),
            captured: false,
            configures: Default::default(),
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

    fn role_taken(&mut self, obj: &WlSurface) -> bool {
        self.cleanup();

        self.surface_mut(obj).is_some_and(|surface| {
            surface.has_role()
                || surface.x.window.is_some()
                || surface
                    .popups
                    .pending
                    .as_ref()
                    .is_some_and(Resource::is_alive)
        })
    }

    fn prepare(&mut self, obj: &WlSurface) -> Option<&mut Surface> {
        self.cleanup();
        self.reset_for_role(obj)
    }

    fn reset_for_role(&mut self, obj: &WlSurface) -> Option<&mut Surface> {
        self.shell.links.forget_child(obj);
        let surface = self.surface_mut(obj)?;
        surface.window.limits = Default::default();
        surface.window.pending_limits = Default::default();
        surface.window.initial_float = None;
        surface.window.anchor_buffer = (false, false);
        surface.window.resize_serial = None;
        surface.window.parent_id = None;
        surface.window.modal = false;
        surface.window.ever_floated = false;
        surface.window.prefer_size = false;
        surface.trace.mapped = false;
        surface.configures.sent = None;
        surface.configures.next = None;
        surface.image.hdr = None;
        surface.discard_image();
        surface.image.upload.lost = false;

        Some(surface)
    }

    fn unmap_surface(&mut self, index: usize) -> bool {
        if self.surfaces[index].mapped {
            self.animate_close(index);
        }

        // If no snapshot read the texture, release its pending uploads now.
        if self.surfaces[index].image.upload.lazy {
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
        self.pointer.motion.invalidate_hit_cache();
        crate::profile::storage::backing(s, crate::profile::storage::Change::Detach);
        s.x.transient_minimized = false;

        if s.layer_shell.role.is_some() {
            s.layer_shell.pending_layout = layers::LayerLayout {
                stack: s.layer_shell.initial_stack,
                ..Default::default()
            };
            s.layer_shell.layout = s.layer_shell.pending_layout;
            s.order.layer = s.layer_shell.initial_stack;
        }

        self.model.remove(s.id);
        s.window.resize_serial = None;
        s.window.ever_floated = false;
        s.window.prefer_size = false;
        s.configures.sent = None;
        s.configures.next = None;

        let id = s.id;
        self.cancel_window_drag(id);

        true
    }
}

/// Lifecycle behaviour of the surface.
trait LifecycleSurface {
    /// After any close snapshot has taken its pixels, forget both the displayed
    /// image and its scaling sources. Viewport requests belong to the surface.
    fn discard_image(&mut self);
}

impl LifecycleSurface for Surface {
    fn discard_image(&mut self) {
        if !self.image.pixels.is_empty() {
            self.image.pixels = PixelStorage::default();
        }
        self.image.upload.lazy = false;
        self.image.solid_rows = Vec::new();
        self.scaling.other = None;
        self.scaling.gpu_pixels = None;
        self.scaling.placement = None;
        self.scaling.downscale = Default::default();
        self.scaling.resample = false;
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
