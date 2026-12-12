//! Protocols that let a focused client own input, as games and virtual machines need:
//! keyboard shortcut inhibitors (`inhibit.rs`), pointer locks and confinement
//! (`constraints.rs`) and relative pointer motion (`relative.rs`).

mod constraints;
mod inhibit;
mod relative;

use crate::handlers::*;
use crate::state::Surface;

/// Inhibitors, pointer constraints and relative pointers of all clients.
#[derive(Default)]
pub(crate) struct InputLock {
    inhibitors: Vec<inhibit::Inhibitor>,
    constraints: Vec<constraints::Constraint>,
    relative: Vec<relative::RelativePointer>,
}

impl InputLock {
    /// Whether any client registered a pointer constraint or relative pointer.
    pub(crate) fn has_pointer_hooks(&self) -> bool {
        !self.relative.is_empty() || !self.constraints.is_empty()
    }
}

/// Picks the surface constraints apply to: `over` when it also has keyboard focus and the
/// session is not locked.
fn constraint_surface<'a, T: PartialEq>(
    locked: bool,
    over: Option<&'a T>,
    focused: Option<&T>,
) -> Option<&'a T> {
    over.filter(|over| !locked && Some(*over) == focused)
}

/// Where real pointer motion takes the pointer once constraints apply.
pub(crate) enum Motion {
    /// The pointer moves to this position (confined surfaces clamp it).
    To(f64, f64),
    /// A lock holds the pointer in place; only relative motion was sent.
    Held,
}

pub fn register(display: &DisplayHandle) {
    inhibit::register(display);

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

    /// The surface whose pointer constraints and relative pointers may act: the one under the
    /// pointer, only with keyboard focus (a hovered window cannot trap the pointer) and never
    /// while the session is locked (the lock client alone owns input).
    fn constraint_target(&self) -> Option<wl_surface::WlSurface> {
        constraint_surface(
            self.session_lock.locked(),
            self.hover.over.as_ref(),
            self.focused.as_ref(),
        )
        .cloned()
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
        if !self.input_lock.has_pointer_hooks() {
            return Motion::To(x, y);
        }

        let over = self.constraint_target();
        self.input_lock
            .relative_motion(over.as_ref(), time, delta, unaccelerated);
        self.input_lock.sync_constraints(over.as_ref());

        let Some(kind) = self.input_lock.active_constraint() else {
            return Motion::To(x, y);
        };

        match kind {
            constraints::Kind::Locked => {
                // Relative events still need their pointer frame.
                self.flush_motion();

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
                    Some(rect) if rect.w > 0 && rect.h > 0 => Motion::To(
                        x.clamp(f64::from(rect.x), f64::from(rect.x + rect.w - 1)),
                        y.clamp(f64::from(rect.y), f64::from(rect.y + rect.h - 1)),
                    ),
                    _ => Motion::To(x, y),
                }
            }
        }
    }
}
