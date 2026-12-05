//! Protocols that let a focused client own input, as games and virtual machines need:
//! keyboard shortcut inhibitors (`inhibit.rs`), pointer locks and confinement
//! (`constraints.rs`) and relative pointer motion (`relative.rs`).

mod constraints;
mod inhibit;
mod relative;

use crate::handlers::*;
use crate::state::Surface;

/// Test hook: start without the shortcut inhibit global, as on hosts that lack it.
const HIDE_INHIBIT: &str = "WM_TEST_NO_SHORTCUTS_INHIBIT";

/// Inhibitors, pointer constraints and relative pointers of all clients.
#[derive(Default)]
pub(crate) struct InputLock {
    inhibitors: Vec<inhibit::Inhibitor>,
    constraints: Vec<constraints::Constraint>,
    relative: Vec<relative::RelativePointer>,
}

/// Where real pointer motion takes the pointer once constraints apply.
pub(crate) enum Motion {
    /// The pointer moves to this position (confined surfaces clamp it).
    To(f64, f64),
    /// A lock holds the pointer in place; only relative motion was sent.
    Held,
}

pub fn register(display: &DisplayHandle) {
    if std::env::var_os(HIDE_INHIBIT).is_none() {
        inhibit::register(display);
    }

    constraints::register(display);
    relative::register(display);
}

impl State {
    /// Keyboard focus changed: activate the inhibitor of the newly focused surface.
    pub(crate) fn input_lock_focus(&mut self) {
        self.input_lock.focus(self.focused.as_ref());
    }

    /// The focused surface asked for every key, compositor shortcuts included,
    /// or the session is locked and only the lock client may see keys.
    pub(crate) fn shortcuts_inhibited(&self) -> bool {
        self.greeter || self.session_lock.locked() || self.input_lock.inhibited()
    }

    /// The pointer left its surface: deactivate that surface's lock or confinement.
    pub(crate) fn input_lock_pointer_left(&mut self) {
        self.input_lock.sync_constraints(None);
    }

    /// Applies pointer constraints to real motion towards `(x, y)` and sends the motion
    /// delta to relative pointers of the client under the pointer.
    pub(crate) fn constrain_motion(
        &mut self,
        time: u32,
        (x, y): (f64, f64),
        delta: (f64, f64),
        unaccelerated: (f64, f64),
    ) -> Motion {
        let over = self.host.over.clone();
        self.input_lock
            .relative_motion(over.as_ref(), time, delta, unaccelerated);
        self.input_lock.sync_constraints(over.as_ref());

        let Some(kind) = self.input_lock.active_constraint() else {
            return Motion::To(x, y);
        };

        match kind {
            constraints::Kind::Locked => {
                // Relative events still need their pointer frame.
                for pointer in self.pointer_targets() {
                    if pointer.version() >= 5 {
                        pointer.frame()
                    }
                }

                Motion::Held
            }
            constraints::Kind::Confined => {
                let content = over
                    .as_ref()
                    .and_then(|surface| self.surfaces.iter().find(|s| &s.obj == surface))
                    .map(Surface::content);

                match content {
                    Some(rect) => Motion::To(
                        x.clamp(f64::from(rect.x), f64::from(rect.x + rect.w - 1)),
                        y.clamp(f64::from(rect.y), f64::from(rect.y + rect.h - 1)),
                    ),
                    None => Motion::To(x, y),
                }
            }
        }
    }
}
