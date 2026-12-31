//! Lock surfaces: the one a lock client makes for each output, and which has the keyboard.

use super::{SessionLock, lock, lock_surface};
use crate::handlers::*;

/// A surface's permanent role and the lock and output it was created for.
pub(crate) struct LockSurface {
    role: lock_surface::ExtSessionLockSurfaceV1,
    owner: lock::ExtSessionLockV1,
    /// Cleared permanently when the output is removed.
    output: Option<u32>,
    configured: Option<(i32, i32)>,
}

impl LockSurface {
    pub(crate) fn is_alive(&self) -> bool {
        self.role.is_alive()
    }

    pub(crate) fn output<'a>(
        &self,
        session: &SessionLock,
        outputs: &'a [crate::state::Output],
    ) -> Option<&'a crate::state::Output> {
        if !self.role.is_alive() || !session.owns(&self.owner) {
            return None;
        }

        let id = self.output?;
        outputs.iter().find(|output| output.id == id)
    }

    pub(crate) fn arrange(
        &mut self,
        session: &SessionLock,
        outputs: &[crate::state::Output],
        serial: &mut u32,
    ) -> Option<wm_core::layout::Rect> {
        let Some(output) = self.output(session, outputs) else {
            self.output = None;
            return None;
        };

        self.configure(output.logical_size(), serial);

        Some(output.canvas)
    }

    fn configure(&mut self, size: (i32, i32), serial: &mut u32) {
        if self.configured == Some(size) {
            return;
        }

        *serial = serial.wrapping_add(1);
        self.role.configure(*serial, size.0 as u32, size.1 as u32);
        self.configured = Some(size);
    }
}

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

impl State {
    /// Gives `surface` the lock surface role and its first configure.
    pub(super) fn attach_lock_surface(
        &mut self,
        object: &lock::ExtSessionLockV1,
        role: lock_surface::ExtSessionLockSurfaceV1,
        surface: &wl_surface::WlSurface,
        output: u32,
    ) {
        if self.surface_mut(surface).is_some_and(|s| s.has_role()) {
            object.post_error(lock::Error::Role, "surface already has a role");
            return;
        }

        if self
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

        if let Some(surf) = self.prepare(surface) {
            surf.order.layer = 2;
            surf.lock = Some(LockSurface {
                role,
                owner: object.clone(),
                output: Some(output),
                configured: None,
            });
        }

        self.arrange();
    }

    /// Surface id of the mapped lock surface that takes keyboard focus while locked: the one on
    /// the primary output, where the password field is, or any until that one is there.
    pub(crate) fn lock_surface_id(&self) -> Option<u32> {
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
