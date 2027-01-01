//! Keyboard shortcut inhibition and the surface pointer constraints follow.

use crate::state::contracts::SeatInputLockState;
use crate::state::{State, Surface};
use wayland_server::protocol::wl_surface;
use wm_core::layout::Rect;

/// Picks the surface constraints apply to: `over` when it also has keyboard focus and the
/// session is not locked.
fn constraint_surface<'a, T: PartialEq>(
    locked: bool,
    over: Option<&'a T>,
    focused: Option<&T>,
) -> Option<&'a T> {
    over.filter(|over| !locked && Some(*over) == focused)
}

impl SeatInputLockState for State {
    /// Keyboard focus changed: synchronize inhibitors and pointer constraints.
    #[inline]
    fn input_lock_focus(&mut self) {
        self.pointer.lock.focus(self.focused.as_ref());
        self.input_lock_geometry();
    }

    /// The focused surface asked for every key, compositor shortcuts included,
    /// or the session is locked and only the lock client may see keys.
    /// Whether only a client's inhibitor (not the greeter or a session lock) holds the shortcuts
    /// back, so the actions that survive it (`Action::survives_inhibitor`) still run.
    #[inline]
    fn inhibitor_only(&self) -> bool {
        !self.session.greeter && !self.session.lock.locked()
    }

    /// Whether a mapped overlay-layer surface currently holds exclusive keyboard focus
    /// (such as a Polkit authentication prompt).
    #[inline]
    fn exclusive_overlay(&self) -> bool {
        self.surfaces.iter().any(|s| {
            s.mapped
                && s.layer_shell.role.is_some()
                && s.layer_shell.layout.stack == 2
                && s.exclusive_keyboard()
        })
    }

    #[inline]
    fn shortcuts_inhibited(&self) -> bool {
        self.session.greeter
            || self.session.lock.locked()
            || self.exclusive_overlay()
            || self.pointer.lock.inhibited()
    }

    /// Geometry and focus have settled, or a new constraint was requested.
    #[inline]
    fn input_lock_geometry(&mut self) {
        let target = self.constraint_target();
        let _ = self.sync_constraint_geometry(target.as_ref());
    }

    /// The pointer left its surface: deactivate that surface's lock or confinement.
    #[inline]
    fn input_lock_pointer_left(&mut self) {
        self.pointer.lock.sync_constraints(None);
    }
}

/// The surface constraints act on, also read when real motion is constrained.
pub(crate) trait ConstraintState: Sized {
    /// The surface whose pointer constraints and relative pointers may act: the one under the
    /// pointer, only with keyboard focus (a hovered window cannot trap the pointer) and never
    /// while the session is locked (the lock client alone owns input).
    fn constraint_target(&self) -> Option<wl_surface::WlSurface>;

    /// Keep relative-pointer routing independent of the content needed by a constraint.
    fn sync_constraint_geometry(&mut self, target: Option<&wl_surface::WlSurface>) -> Option<Rect>;
}

impl ConstraintState for State {
    /// The surface whose pointer constraints and relative pointers may act: the one under the
    /// pointer, only with keyboard focus (a hovered window cannot trap the pointer) and never
    /// while the session is locked (the lock client alone owns input).
    #[inline]
    fn constraint_target(&self) -> Option<wl_surface::WlSurface> {
        constraint_surface(
            self.session.lock.locked(),
            self.pointer.hover.over.as_ref(),
            self.focused.as_ref(),
        )
        .cloned()
    }

    /// Keep relative-pointer routing independent of the content needed by a constraint.
    #[inline]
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
