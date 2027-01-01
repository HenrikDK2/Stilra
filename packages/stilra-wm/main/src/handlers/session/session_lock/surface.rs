//! Lock surfaces: the one a lock client makes for each output, and which has the keyboard.

use super::{lock, lock_surface};
use crate::handlers::cleanup::LifecycleCleanupState as _;
use crate::handlers::role::RoleState as _;
use crate::handlers::*;
use crate::state::access::AccessState as _;
use crate::window_management::arrange::ArrangeState as _;
use crate::window_management::window::WindowSurface as _;

pub(crate) use wm_seat_model::session_lock::LockSurface;

impl Dispatch<lock_surface::ExtSessionLockSurfaceV1, Data<wl_surface::WlSurface>> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        object: &lock_surface::ExtSessionLockSurfaceV1,
        request: lock_surface::Request,
        data: &Data<wl_surface::WlSurface>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        crate::handlers::pending::note(state, object, data, request.opcode());
    }

    fn destroyed(
        state: &mut Self,
        _: wayland_server::backend::ClientId,
        _: &lock_surface::ExtSessionLockSurfaceV1,
        _: &Data<wl_surface::WlSurface>,
    ) {
        state.note_resource_loss();
        state.arrange();
    }
}

/// Gives `surface` the lock surface role and its first configure.
pub(super) fn attach_lock_surface(
    state: &mut State,
    object: &lock::ExtSessionLockV1,
    role: lock_surface::ExtSessionLockSurfaceV1,
    surface: &wl_surface::WlSurface,
    output: u32,
) {
    if state.surface_mut(surface).is_some_and(|s| s.has_role()) {
        object.post_error(lock::Error::Role, "surface already has a role");
        return;
    }

    if state
        .surfaces
        .iter()
        .filter_map(|s| s.lock.as_ref())
        .any(|lock| lock.output == Some(output) && lock.owner == *object && lock.is_alive())
    {
        object.post_error(
            lock::Error::DuplicateOutput,
            "output already has a lock surface",
        );
        return;
    }

    if let Some(surf) = state.prepare(surface) {
        surf.order.layer = 2;
        surf.lock = Some(LockSurface {
            role,
            owner: object.clone(),
            output: Some(output),
            configured: None,
        });
    }

    state.arrange();
}

/// Behaviour of [`State`] for this module.
pub(crate) trait SessionLockSurfaceState: Sized {
    /// Surface id of the mapped lock surface that takes keyboard focus while locked: the one on
    /// the primary output, where the password field is, or any until that one is there.
    fn lock_surface_id(&self) -> Option<u32>;
}

impl SessionLockSurfaceState for State {
    /// Surface id of the mapped lock surface that takes keyboard focus while locked: the one on
    /// the primary output, where the password field is, or any until that one is there.
    fn lock_surface_id(&self) -> Option<u32> {
        let primary = self.displays.monitors.primary(&self.outputs);
        let primary = self.outputs.get(primary).map(|output| output.id);
        let shown = self.surfaces.iter().filter(|s| s.mapped).filter_map(|s| {
            let lock = s.lock.as_ref()?;
            let output = lock.output(&self.session.lock, &self.outputs)?;
            Some((s.id, output.id))
        });

        shown
            .min_by_key(|&(_, output)| Some(output) != primary)
            .map(|(id, _)| id)
    }
}
