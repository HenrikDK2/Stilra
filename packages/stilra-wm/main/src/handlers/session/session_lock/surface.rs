//! Lock surfaces: the one a lock client makes for each output, and which has the keyboard.

use crate::handlers::role::RoleState as _;
use crate::handlers::*;
use crate::window_management::arrange::ArrangeState as _;
use wayland_protocols::ext::session_lock::v1::server::ext_session_lock_surface_v1 as lock_surface;
use wayland_protocols::ext::session_lock::v1::server::ext_session_lock_v1 as lock;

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
