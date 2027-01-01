//! `ext_session_lock_v1`: the lock client takes the screen and the input.
//!
//! While locked, `arrange` hides every surface but lock surfaces, keyboard
//! focus stays on a lock surface, and no binding runs. The output shows the
//! background color wherever no lock surface is mapped. Only the owning
//! client's `unlock_and_destroy` unlocks: a crash, a protocol error or
//! abandoning the lock before `locked` leaves the session locked. `locked`
//! follows the first presented frame of the locked scene. Recovery runs on a
//! supervised private connection.

use crate::capture::jobs::CaptureJobsDone as _;
use crate::capture::share::shortcuts::PortalShortcuts as _;
use crate::handlers::cursor_shape::SeatCursorShapeState as _;
use crate::handlers::selection::data_device::DataDeviceState as _;
use crate::handlers::selection::dnd_grab::DndGrabState as _;
use crate::handlers::selection::primary_selection::PrimaryControlState as _;
use crate::handlers::session::session_lock::presented::SessionLockPresentedState as _;
use crate::handlers::session_lock::presented::{announce_lock, reset_lock_presentation};
use crate::handlers::session_lock::surface::attach_lock_surface;
use crate::handlers::system_bell::clear_bell_flash;
use crate::input::input_devices::touch::TouchState as _;
use crate::input::pointer::PointerEventState as _;
use crate::input::pointer::grab::PointerGrabState as _;
use crate::input::virtual_input::VirtualInputState as _;
use crate::render::animation::hooks::AnimationHooksState as _;
use crate::render::animation::session::AnimationSessionState as _;
use crate::session::idle::evaluate::IdleEvaluateState as _;
use crate::state::access::AccessState as _;
use crate::user_data::Data;
use crate::window_management::arrange::ArrangeState as _;
use crate::window_management::panel_capture::PanelCaptureLive as _;
pub(crate) mod presented;
pub(crate) mod recovery;
pub(crate) mod surface;

pub(crate) use wm_seat_model::session_lock::LockSurface;

use crate::handlers::*;
use crate::trace::Event;
use wayland_protocols::ext::session_lock::v1::server::{
    ext_session_lock_manager_v1 as manager, ext_session_lock_surface_v1 as lock_surface,
    ext_session_lock_v1 as lock,
};

/// Protocol version advertised.
const VERSION: u32 = 1;

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::ExtSessionLockManagerV1, _>(VERSION, Data(()));
}

// Sandboxed clients must not lock the session.
restricted!(manager::ExtSessionLockManagerV1);

requests!(
    manager::ExtSessionLockManagerV1,
    Data<()>,
    |state, _object, req, _data, init| {
        if let manager::Request::Lock { id } = req {
            let object = init.init(id, Data(()));
            take_lock(state, object);
        }
    }
);

impl Dispatch<lock::ExtSessionLockV1, Data<()>> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        object: &lock::ExtSessionLockV1,
        req: lock::Request,
        _: &Data<()>,
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        match req {
            lock::Request::GetLockSurface {
                id,
                surface,
                output,
            } => {
                let role = init.init(id, Data(surface.clone()));

                if state.session.lock.owns(object) {
                    attach_lock_surface(
                        state,
                        object,
                        role,
                        &surface,
                        crate::output::outputs::output_id(&output),
                    );
                }
            }
            lock::Request::UnlockAndDestroy => unlock_from(state, object),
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
        _: &Data<()>,
    ) {
        // A crashed or erroring lock client never unlocks: stay locked.
        if state.session.lock.owns(object) {
            state.session.lock.clear_owner();
            state.trace.push(Event::Number("lock-client", 0));
            state.arrange();
        }
    }
}

/// Initial locks are public. Recovery requires the current private connection.
fn take_lock(state: &mut State, object: lock::ExtSessionLockV1) {
    let was_locked = state.session.lock.locked();
    if was_locked
        && (state.session.lock.has_owner()
            || !state
                .session
                .lock
                .recovery()
                .is_some_and(|child| child.accepts(&object)))
    {
        object.finished();
        return;
    }
    if !was_locked {
        state.refresh_virtual_input(crate::input::ownership::Refresh::Lock);
    }

    state.session.lock.engage();
    // Drop any client cursor: only the lock client may draw one now.
    state.set_cursor_shape(wm_input::cursor::DEFAULT);
    state.session.lock.set_owner(object.clone());
    state.trace.push(Event::Number("lock-client", 1));

    if !was_locked {
        state.panel_capture_changed();
        clear_bell_flash(state);
        state.cancel_animations_for_lock();
        state.capture_lock_changed();
        state.trace.push(Event::Number("session-lock", 1));
    }

    session_changed(state);
    announce_lock(state, object);
}

/// The owner asked to unlock.
fn unlock_from(state: &mut State, object: &lock::ExtSessionLockV1) {
    if !state.session.lock.owns(object) {
        return;
    }

    if !state.lock_presented() {
        object.post_error(lock::Error::InvalidUnlock, "unlock before locked");
        return;
    }

    if let Some(child) = state.session.lock.recovery_mut() {
        if child.accepts(object) {
            child.requested = true;
        }
        // The request alone does not establish a successful PAM check.
        return;
    }

    finish_unlock(state);
}

fn finish_unlock(state: &mut State) {
    state.session.lock.attempts = 0;
    state.session.lock.quick = 0;
    state.session.lock.release();
    state.reveal_desktop();
    state.panel_capture_changed();
    state.session.lock.clear_owner();
    reset_lock_presentation(state);
    state.capture_lock_changed();
    state.shell.foreign.changed();
    state.trace.push(Event::Number("session-lock", 0));
    session_changed(state);
}

/// Lock state changed: redraw everything, move focus and pointer.
pub(crate) fn session_changed(state: &mut State) {
    state.portal_shortcuts_release_all();
    state.cancel_input_drag();
    state.seat.pointer_focus.grab.cancel();
    state.cancel_touches();
    let time = (stilra_sys::time::monotonic_ns() / 1_000_000) as u32;
    state.serial = state.serial.wrapping_add(1);
    state.seat.handlers.tablets.clear_focus(state.serial, time);
    state.dirty.add(state.bounds());
    let focused_before = state.focused.clone();
    state.arrange();
    if state.focused == focused_before {
        state.clipboard_focus();
        state.primary_focus();
    }

    state.pointer_leave();
    let (x, y) = state.pointer.hover.position;
    state.repoint(0, x, y);
    state.idle_session_lock_changed();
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
