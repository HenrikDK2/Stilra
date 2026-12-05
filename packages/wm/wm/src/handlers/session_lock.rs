//! `ext_session_lock_v1`: the lock client takes the screen and the input.
//!
//! While locked, `arrange` hides every surface but lock surfaces, keyboard
//! focus stays on a lock surface, and no binding runs. The output shows the
//! background color wherever no lock surface is mapped. Only the owning
//! client's `unlock_and_destroy` unlocks: a crash or a protocol error leaves
//! the session locked, and a new lock client may take over.

use super::*;
use crate::trace::Event;
use wayland_protocols::ext::session_lock::v1::server::{
    ext_session_lock_manager_v1 as manager, ext_session_lock_surface_v1 as lock_surface,
    ext_session_lock_v1 as lock,
};

/// Protocol version advertised.
const VERSION: u32 = 1;

/// Whether the session is locked, and which client holds the lock.
#[derive(Default)]
pub struct SessionLock {
    /// Content is hidden and input restricted.
    locked: bool,
    /// Lock object of the live lock client; `None` after a crash.
    owner: Option<lock::ExtSessionLockV1>,
}

impl SessionLock {
    /// Whether the session is locked, with or without a live lock client.
    pub(crate) fn locked(&self) -> bool {
        self.locked
    }

    fn owns(&self, object: &lock::ExtSessionLockV1) -> bool {
        self.owner.as_ref() == Some(object)
    }
}

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::ExtSessionLockManagerV1, _>(VERSION, ());
}

// Sandboxed clients must not lock the session.
restricted!(manager::ExtSessionLockManagerV1);

requests!(
    manager::ExtSessionLockManagerV1,
    (),
    |state, _object, req, _data, init| {
        if let manager::Request::Lock { id } = req {
            let object = init.init(id, ());
            state.take_lock(object);
        }
    }
);

impl Dispatch<lock::ExtSessionLockV1, ()> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        object: &lock::ExtSessionLockV1,
        req: lock::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        match req {
            lock::Request::GetLockSurface { id, surface, .. } => {
                let role = init.init(id, surface.clone());

                if state.session_lock.owns(object) {
                    state.attach_lock_surface(object, role, &surface);
                }
            }
            lock::Request::UnlockAndDestroy => state.unlock_from(object),
            lock::Request::Destroy => {
                // `locked` goes out with the lock, so every owner destroy is a violation.
                if state.session_lock.owns(object) {
                    object.post_error(
                        lock::Error::InvalidDestroy,
                        "destroy while locked; use unlock_and_destroy",
                    );
                }
            }
            _ => {}
        }
    }

    fn destroyed(
        state: &mut Self,
        _: wayland_server::backend::ClientId,
        object: &lock::ExtSessionLockV1,
        _: &(),
    ) {
        // A crashed or erroring lock client never unlocks: stay locked.
        if state.session_lock.owns(object) {
            state.session_lock.owner = None;
            state.trace.push(Event::Number("lock-client", 0));
        }
    }
}

requests!(
    lock_surface::ExtSessionLockSurfaceV1,
    wl_surface::WlSurface,
    |_state, _object, _req, _data, _init| {}
);

/// Tells a lock surface its size when it changed since the last configure.
pub(crate) fn configure(
    surface: &mut crate::state::Surface,
    rect: wm_core::layout::Rect,
    scale: crate::scale::Scale,
    serial: &mut u32,
) {
    let Some(role) = &surface.lock else {
        return;
    };

    let configured = (rect.w, rect.h, false, false);

    if surface.configured == Some(configured) {
        return;
    }

    *serial = serial.wrapping_add(1);
    let (width, height) = scale.size_to_logical((rect.w, rect.h));
    role.configure(*serial, width as u32, height as u32);
    surface.configured = Some(configured);
}

impl State {
    /// A client asked to lock: it takes the lock unless a live client holds it.
    fn take_lock(&mut self, object: lock::ExtSessionLockV1) {
        if self
            .session_lock
            .owner
            .as_ref()
            .is_some_and(|o| o.is_alive())
        {
            object.finished();
            return;
        }

        let was_locked = self.session_lock.locked;
        self.session_lock.locked = true;
        self.session_lock.owner = Some(object.clone());
        self.trace.push(Event::Number("lock-client", 1));

        if !was_locked {
            self.trace.push(Event::Number("session-lock", 1));
        }

        self.session_changed();
        object.locked();
    }

    /// The owner asked to unlock.
    fn unlock_from(&mut self, object: &lock::ExtSessionLockV1) {
        if !self.session_lock.owns(object) {
            return;
        }

        self.session_lock.locked = false;
        self.session_lock.owner = None;
        self.trace.push(Event::Number("session-lock", 0));
        self.session_changed();
    }

    /// Gives `surface` the lock surface role and its first configure.
    fn attach_lock_surface(
        &mut self,
        object: &lock::ExtSessionLockV1,
        role: lock_surface::ExtSessionLockSurfaceV1,
        surface: &wl_surface::WlSurface,
    ) {
        let duplicate = self.surfaces.iter().any(|s| s.lock.is_some());
        let (width, height) = self.logical_size();

        if self.surface_mut(surface).is_some_and(|s| s.has_role()) {
            object.post_error(lock::Error::Role, "surface already has a role");
            return;
        }

        if duplicate {
            object.post_error(
                lock::Error::DuplicateOutput,
                "output already has a lock surface",
            );
            return;
        }

        self.serial = self.serial.wrapping_add(1);
        role.configure(self.serial, width as u32, height as u32);

        let configured = (self.w, self.h, false, false);

        if let Some(surf) = self.prepare(surface) {
            surf.stack = 2;
            surf.lock = Some(role);
            surf.configured = Some(configured);
        }
    }

    /// Surface id of the mapped lock surface, which takes keyboard focus while locked.
    pub(crate) fn lock_surface_id(&self) -> Option<u32> {
        self.surfaces
            .iter()
            .find(|s| s.mapped && s.lock.is_some())
            .map(|s| s.id)
    }

    /// Lock state changed: redraw everything, move focus and pointer.
    fn session_changed(&mut self) {
        self.cancel_touches();
        let time = (stilra_sys::time::monotonic_ns() / 1_000_000) as u32;
        self.serial = self.serial.wrapping_add(1);
        self.tablets.clear_focus(self.serial, time);
        self.dirty.add(self.bounds());
        self.arrange();
        self.pointer_leave();
        let (x, y) = self.host.position;
        self.repoint(0, x, y);
    }
}
