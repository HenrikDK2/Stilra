//! Taking a surface for a new role: protocol handlers sweep dead objects first.
use crate::handlers::cleanup::LifecycleCleanupState as _;
use crate::input::pointer::hit::PointerHitState as _;
use crate::state::access::AccessState as _;
use crate::state::place::PlaceState as _;
use crate::state::{State, Surface};
use crate::window_management::lifecycle::LifecycleState as _;
use crate::window_management::window::WindowSurface as _;
use wayland_server::{Resource, protocol::wl_surface::WlSurface};

pub(crate) trait RoleState {
    /// The client may immediately reuse this wl_surface in the same dispatch.
    /// The backend still considers the role live during its destroy request.
    fn destroy_subsurface(&mut self, surface: &WlSurface);
    /// Whether `obj` already holds a live role; `prepare` must not run then,
    /// since it resets the pixels of a mapped surface.
    fn role_taken(&mut self, obj: &WlSurface) -> bool;
    /// Resets `obj` for a new role after dropping what its last one left behind.
    fn prepare(&mut self, obj: &WlSurface) -> Option<&mut Surface>;
}

impl RoleState for State {
    fn destroy_subsurface(&mut self, surface: &WlSurface) {
        if self.remove_matching_surfaces(|s| &s.obj == surface) {
            self.invalidate_hit_cache();
            self.position_children();
        }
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
}
