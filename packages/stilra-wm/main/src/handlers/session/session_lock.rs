//! `ext_session_lock_v1`: the lock client takes the screen and the input.
//!
//! While locked, `arrange` hides every surface but lock surfaces, keyboard
//! focus stays on a lock surface, and no binding runs. The output shows the
//! background color wherever no lock surface is mapped. Only the owning
//! client's `unlock_and_destroy` unlocks: a crash, a protocol error or
//! abandoning the lock before `locked` leaves the session locked. `locked`
//! follows the first presented frame of the locked scene. Recovery runs on a
//! supervised private connection.

mod presented;
mod recovery;

use crate::handlers::*;
use crate::trace::Event;
use wayland_protocols::ext::session_lock::v1::server::{
    ext_session_lock_manager_v1 as manager, ext_session_lock_surface_v1 as lock_surface,
    ext_session_lock_v1 as lock,
};

/// Protocol version advertised.
const VERSION: u32 = 1;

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

/// Whether the session is locked, and which client holds the lock.
#[derive(Default)]
pub struct SessionLock {
    /// Content is hidden and input restricted.
    locked: bool,
    /// Lock object of the live lock client; `None` after a crash.
    owner: Option<lock::ExtSessionLockV1>,
    recovery: Option<recovery::Recovery>,
    /// Replacements started since the last mapped one (or unlock).
    attempts: u8,
    /// Mapped replacements in a row that died within seconds.
    quick: u8,
    started: Option<u64>,
    presentation: presented::Presentation,
    #[cfg(feature = "testing")]
    pub(crate) fixture: Option<std::process::Command>,
}

impl SessionLock {
    #[cfg(feature = "unit-tests")]
    pub(crate) fn set_locked(&mut self, locked: bool) {
        self.locked = locked;
    }

    /// Whether the session is locked, with or without a live lock client.
    pub(crate) fn locked(&self) -> bool {
        self.locked
    }

    /// Only private recovery takes over the watcher's child retry and
    /// suspend delay. Public owners cannot vouch for a drawn lock screen.
    pub(crate) fn watcher_managed(&self) -> bool {
        self.locked && self.recovery.is_some()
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
            lock::Request::GetLockSurface {
                id,
                surface,
                output,
            } => {
                let role = init.init(id, surface.clone());

                if state.session.lock.owns(object) {
                    state.attach_lock_surface(
                        object,
                        role,
                        &surface,
                        crate::output::outputs::output_id(&output),
                    );
                }
            }
            lock::Request::UnlockAndDestroy => state.unlock_from(object),
            // Before `locked` the owner may abandon the lock; it stays locked.
            lock::Request::Destroy if state.session.lock.owns(object) && state.lock_presented() => {
                object.post_error(
                    lock::Error::InvalidDestroy,
                    "destroy while locked; use unlock_and_destroy",
                );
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
        if state.session.lock.owns(object) {
            state.session.lock.owner = None;
            state.trace.push(Event::Number("lock-client", 0));
            state.arrange();
        }
    }
}

impl Dispatch<lock_surface::ExtSessionLockSurfaceV1, wl_surface::WlSurface> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        object: &lock_surface::ExtSessionLockSurfaceV1,
        request: lock_surface::Request,
        _: &wl_surface::WlSurface,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        crate::handlers::pending::note(state, object, request.opcode());
    }

    fn destroyed(
        state: &mut Self,
        _: wayland_server::backend::ClientId,
        _: &lock_surface::ExtSessionLockSurfaceV1,
        _: &wl_surface::WlSurface,
    ) {
        state.arrange();
    }
}

impl State {
    /// Initial locks are public. Recovery requires the current private connection.
    fn take_lock(&mut self, object: lock::ExtSessionLockV1) {
        let was_locked = self.session.lock.locked;
        if was_locked
            && (self.session.lock.owner.is_some()
                || !self
                    .session
                    .lock
                    .recovery
                    .as_ref()
                    .is_some_and(|child| child.accepts(&object)))
        {
            object.finished();
            return;
        }
        if !was_locked {
            self.refresh_virtual_input(crate::input::ownership::Refresh::Lock);
        }
        self.session.lock.locked = true;
        // Drop any client cursor: only the lock client may draw one now.
        self.set_cursor_shape(crate::handlers::cursor_shape::DEFAULT);
        self.session.lock.owner = Some(object.clone());
        self.trace.push(Event::Number("lock-client", 1));

        if !was_locked {
            self.panel_capture_changed();
            self.clear_bell_flash();
            self.cancel_animations_for_lock();
            self.capture_lock_changed();
            self.trace.push(Event::Number("session-lock", 1));
        }

        self.session_changed();
        self.announce_lock(object);
    }

    /// The owner asked to unlock.
    fn unlock_from(&mut self, object: &lock::ExtSessionLockV1) {
        if !self.session.lock.owns(object) {
            return;
        }
        if !self.lock_presented() {
            object.post_error(lock::Error::InvalidUnlock, "unlock before locked");
            return;
        }

        if let Some(child) = &mut self.session.lock.recovery {
            if child.accepts(object) {
                child.requested = true;
            }
            // The request alone does not establish a successful PAM check.
            return;
        }
        self.finish_unlock();
    }

    fn finish_unlock(&mut self) {
        self.session.lock.attempts = 0;
        self.session.lock.quick = 0;
        self.session.lock.locked = false;
        self.reveal_desktop();
        self.panel_capture_changed();
        self.session.lock.owner = None;
        self.reset_lock_presentation();
        self.capture_lock_changed();
        self.shell.foreign.changed();
        self.trace.push(Event::Number("session-lock", 0));
        self.session_changed();
    }

    /// Gives `surface` the lock surface role and its first configure.
    fn attach_lock_surface(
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

    /// Surface id of the mapped lock surface, which takes keyboard focus while locked.
    pub(crate) fn lock_surface_id(&self) -> Option<u32> {
        self.surfaces
            .iter()
            .find(|s| {
                s.mapped
                    && s.lock.as_ref().is_some_and(|lock| {
                        lock.output(&self.session.lock, &self.outputs).is_some()
                    })
            })
            .map(|s| s.id)
    }

    /// Lock state changed: redraw everything, move focus and pointer.
    pub(crate) fn session_changed(&mut self) {
        self.portal_shortcuts_release_all();
        self.cancel_input_drag();
        self.seat.pointer_focus.grab.cancel();
        self.cancel_touches();
        let time = (stilra_sys::time::monotonic_ns() / 1_000_000) as u32;
        self.serial = self.serial.wrapping_add(1);
        self.seat.handlers.tablets.clear_focus(self.serial, time);
        self.dirty.add(self.bounds());
        let focused_before = self.focused.clone();
        self.arrange();
        if self.focused == focused_before {
            self.clipboard_focus();
            self.primary_focus();
        }
        self.pointer_leave();
        let (x, y) = self.pointer.hover.position;
        self.repoint(0, x, y);
        self.idle_session_lock_changed();
    }
}

#[cfg(feature = "unit-tests")]
mod isolation_tests;
#[cfg(feature = "unit-tests")]
mod key_privacy;

#[cfg(feature = "unit-tests")]
mod powered_off_tests;
#[cfg(feature = "unit-tests")]
mod presented_tests;
#[cfg(feature = "unit-tests")]
mod recovery_tests;
