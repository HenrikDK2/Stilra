//! Protocols that let a focused client own input, as games and virtual machines need:
//! keyboard shortcut inhibitors (`inhibit.rs`), pointer locks and confinement
//! (`constraints.rs`) and relative pointer motion (`relative.rs`).

use crate::input::pointer::PointerEventStateApi as _;
use crate::input::pointer::coalesce::CoalesceState as _;
use crate::window_management::layers::LayersSurface as _;
mod constraints;
mod inhibit;
mod relative;

#[cfg(feature = "unit-tests")]
mod geometry_tests;
#[cfg(feature = "unit-tests")]
mod tests;

use crate::handlers::*;
use crate::state::Surface;
use wm_core::layout::Rect;

/// A confinement has no usable position when its content rectangle is empty.
fn confined_position(rect: Rect, (x, y): (f64, f64)) -> Option<(f64, f64)> {
    if rect.is_empty() {
        return None;
    }

    let left = f64::from(rect.x);
    let top = f64::from(rect.y);
    let right = left + f64::from(rect.w) - 1.0;
    let bottom = top + f64::from(rect.h) - 1.0;

    Some((x.clamp(left, right), y.clamp(top, bottom)))
}

use wm_seat_model::input_lock::Kind;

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

/// Behaviour of [`State`] for this module.
pub(crate) trait SeatInputLockState: Sized {
    /// Keyboard focus changed: synchronize inhibitors and pointer constraints.
    fn input_lock_focus(&mut self);

    /// The focused surface asked for every key, compositor shortcuts included,
    /// or the session is locked and only the lock client may see keys.
    /// Whether only a client's inhibitor (not the greeter or a session lock) holds the shortcuts
    /// back, so the actions that survive it (`Action::survives_inhibitor`) still run.
    fn inhibitor_only(&self) -> bool;

    /// Whether a mapped overlay-layer surface currently holds exclusive keyboard focus
    /// (such as a Polkit authentication prompt).
    fn exclusive_overlay(&self) -> bool;

    fn shortcuts_inhibited(&self) -> bool;

    /// Geometry and focus have settled, or a new constraint was requested.
    fn input_lock_geometry(&mut self);

    /// The pointer left its surface: deactivate that surface's lock or confinement.
    fn input_lock_pointer_left(&mut self);

    /// Applies pointer constraints to real motion towards `(x, y)` and sends the motion
    /// delta to relative pointers of the client under the pointer.
    fn constrain_motion(
        &mut self,
        time: u32,
        position: (f64, f64),
        delta: (f64, f64),
        unaccelerated: (f64, f64),
    ) -> Motion;
}

impl SeatInputLockState for State {
    /// Keyboard focus changed: synchronize inhibitors and pointer constraints.
    fn input_lock_focus(&mut self) {
        self.pointer.lock.focus(self.focused.as_ref());
        self.input_lock_geometry();
    }

    /// The focused surface asked for every key, compositor shortcuts included,
    /// or the session is locked and only the lock client may see keys.
    /// Whether only a client's inhibitor (not the greeter or a session lock) holds the shortcuts
    /// back, so the actions that survive it (`Action::survives_inhibitor`) still run.
    fn inhibitor_only(&self) -> bool {
        !self.session.greeter && !self.session.lock.locked()
    }

    /// Whether a mapped overlay-layer surface currently holds exclusive keyboard focus
    /// (such as a Polkit authentication prompt).
    fn exclusive_overlay(&self) -> bool {
        self.surfaces.iter().any(|s| {
            s.mapped
                && s.layer_shell.role.is_some()
                && s.layer_shell.layout.stack == 2
                && s.exclusive_keyboard()
        })
    }

    fn shortcuts_inhibited(&self) -> bool {
        self.session.greeter
            || self.session.lock.locked()
            || self.exclusive_overlay()
            || self.pointer.lock.inhibited()
    }

    /// Geometry and focus have settled, or a new constraint was requested.
    fn input_lock_geometry(&mut self) {
        let target = self.constraint_target();
        let _ = self.sync_constraint_geometry(target.as_ref());
    }

    /// The pointer left its surface: deactivate that surface's lock or confinement.
    fn input_lock_pointer_left(&mut self) {
        self.pointer.lock.sync_constraints(None);
    }

    /// Applies pointer constraints to real motion towards `(x, y)` and sends the motion
    /// delta to relative pointers of the client under the pointer.
    fn constrain_motion(
        &mut self,
        time: u32,
        (x, y): (f64, f64),
        delta: (f64, f64),
        unaccelerated: (f64, f64),
    ) -> Motion {
        if !self.pointer.lock.has_pointer_hooks() {
            return Motion::To(x, y);
        }

        let over = self.constraint_target();
        self.pointer
            .lock
            .relative_motion(over.as_ref(), time, delta, unaccelerated);
        let content = self.sync_constraint_geometry(over.as_ref());

        let Some(kind) = self.pointer.lock.active_constraint() else {
            return Motion::To(x, y);
        };

        match kind {
            Kind::Locked => {
                // Relative events still need their pointer frame.
                self.flush_motion();

                for pointer in self.pointer_targets() {
                    if pointer.version() >= 5 {
                        pointer.frame()
                    }
                }

                Motion::Held
            }
            Kind::Confined => {
                let (x, y) = content
                    .and_then(|rect| confined_position(rect, (x, y)))
                    .unwrap_or((x, y));
                Motion::To(x, y)
            }
        }
    }
}

/// Private helpers of [`State`] for this module.
trait SeatInputLockLocalState: Sized {
    /// The surface whose pointer constraints and relative pointers may act: the one under the
    /// pointer, only with keyboard focus (a hovered window cannot trap the pointer) and never
    /// while the session is locked (the lock client alone owns input).
    fn constraint_target(&self) -> Option<wl_surface::WlSurface>;

    /// Keep relative-pointer routing independent of the content needed by a constraint.
    fn sync_constraint_geometry(&mut self, target: Option<&wl_surface::WlSurface>) -> Option<Rect>;
}

impl SeatInputLockLocalState for State {
    /// The surface whose pointer constraints and relative pointers may act: the one under the
    /// pointer, only with keyboard focus (a hovered window cannot trap the pointer) and never
    /// while the session is locked (the lock client alone owns input).
    fn constraint_target(&self) -> Option<wl_surface::WlSurface> {
        constraint_surface(
            self.session.lock.locked(),
            self.pointer.hover.over.as_ref(),
            self.focused.as_ref(),
        )
        .cloned()
    }

    /// Keep relative-pointer routing independent of the content needed by a constraint.
    fn sync_constraint_geometry(&mut self, target: Option<&wl_surface::WlSurface>) -> Option<Rect> {
        if self.pointer.lock.constraints.is_empty() {
            return None;
        }

        let content = target
            .and_then(|surface| self.surfaces.iter().find(|s| &s.obj == surface))
            .filter(|surface| surface.mapped && surface.rect.is_some())
            .map(Surface::content)
            .filter(|rect| !rect.is_empty());
        self.pointer
            .lock
            .sync_constraints(target.filter(|_| content.is_some()));
        content
    }
}
