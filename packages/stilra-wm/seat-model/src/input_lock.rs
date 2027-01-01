//! Inhibitors, pointer constraints and relative pointers of all clients: the protocol
//! objects and which of them are active. The protocol dispatch stays with the
//! compositor.

use wayland_protocols::wp::keyboard_shortcuts_inhibit::zv1::server::zwp_keyboard_shortcuts_inhibitor_v1 as inhibitor;
use wayland_protocols::wp::pointer_constraints::zv1::server::{
    zwp_confined_pointer_v1 as confined, zwp_locked_pointer_v1 as locked,
};
use wayland_protocols::wp::relative_pointer::zv1::server::zwp_relative_pointer_v1 as relative;
use wayland_server::Resource;
use wayland_server::protocol::wl_surface;

pub type RelativePointer = relative::ZwpRelativePointerV1;

/// Protocol timestamps are microseconds; motion arrives with millisecond times.
const MICROS_PER_MILLI: u64 = 1000;

#[derive(Default)]
pub struct InputLock {
    pub inhibitors: Vec<Inhibitor>,
    pub constraints: Vec<Constraint>,
    pub relative: Vec<RelativePointer>,
}

pub struct Inhibitor {
    pub object: inhibitor::ZwpKeyboardShortcutsInhibitorV1,
    pub surface: wl_surface::WlSurface,
    /// `active` was sent: the surface has keyboard focus.
    pub active: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Locked,
    Confined,
}

pub enum Object {
    Locked(locked::ZwpLockedPointerV1),
    Confined(confined::ZwpConfinedPointerV1),
}

impl Object {
    #[inline]
    pub fn is_alive(&self) -> bool {
        match self {
            Self::Locked(object) => object.is_alive(),
            Self::Confined(object) => object.is_alive(),
        }
    }

    #[inline]
    pub fn id(&self) -> wayland_server::backend::ObjectId {
        match self {
            Self::Locked(object) => object.id(),
            Self::Confined(object) => object.id(),
        }
    }

    #[inline]
    pub fn kind(&self) -> Kind {
        match self {
            Self::Locked(_) => Kind::Locked,
            Self::Confined(_) => Kind::Confined,
        }
    }

    /// Sends `locked`/`confined` when `active`, else `unlocked`/`unconfined`.
    #[inline]
    pub fn announce(&self, active: bool) {
        match (self, active) {
            (Self::Locked(object), true) => object.locked(),
            (Self::Locked(object), false) => object.unlocked(),
            (Self::Confined(object), true) => object.confined(),
            (Self::Confined(object), false) => object.unconfined(),
        }
    }
}

pub struct Constraint {
    pub object: Object,
    pub surface: wl_surface::WlSurface,
    /// A oneshot constraint never activates again once deactivated.
    pub oneshot: bool,
    pub active: bool,
    pub spent: bool,
}

impl InputLock {
    /// Whether any client registered a pointer constraint or relative pointer.
    #[inline]
    pub fn has_pointer_hooks(&self) -> bool {
        !self.relative.is_empty() || !self.constraints.is_empty()
    }

    /// Sends `active` to the focused surface's inhibitor and `inactive` to the one losing focus.
    #[inline]
    pub fn focus(&mut self, focused: Option<&wl_surface::WlSurface>) {
        self.inhibitors.retain(|i| i.object.is_alive());

        for entry in &mut self.inhibitors {
            let focus = Some(&entry.surface) == focused;

            if focus == entry.active {
                continue;
            }

            if focus {
                entry.object.active();
            } else {
                entry.object.inactive();
            }

            entry.active = focus;
        }
    }

    #[inline]
    pub fn inhibited(&self) -> bool {
        self.inhibitors
            .iter()
            .any(|i| i.active && i.object.is_alive())
    }

    /// Activates the constraint of the surface under the pointer and deactivates the rest.
    #[inline]
    pub fn sync_constraints(&mut self, over: Option<&wl_surface::WlSurface>) {
        self.constraints
            .retain(|c| c.object.is_alive() && c.surface.is_alive());

        for constraint in &mut self.constraints {
            let wanted = !constraint.spent && Some(&constraint.surface) == over;

            if wanted == constraint.active {
                continue;
            }

            constraint.object.announce(wanted);
            constraint.active = wanted;

            if !wanted && constraint.oneshot {
                constraint.spent = true;
            }
        }
    }

    #[inline]
    pub fn active_constraint(&self) -> Option<Kind> {
        self.constraints
            .iter()
            .find(|c| c.active)
            .map(|c| c.object.kind())
    }

    pub fn add_constraint(
        &mut self,
        object: Object,
        surface: wl_surface::WlSurface,
        oneshot: bool,
    ) {
        self.constraints.push(Constraint {
            object,
            surface,
            oneshot,
            active: false,
            spent: false,
        });
    }

    pub fn remove_constraint(&mut self, id: &wayland_server::backend::ObjectId) {
        self.constraints.retain(|c| &c.object.id() != id);
    }

    /// Whether the client owning `surface` holds a relative pointer.
    #[inline]
    pub fn has_relative(&self, surface: &wl_surface::WlSurface) -> bool {
        self.relative
            .iter()
            .any(|pointer| pointer.is_alive() && pointer.id().same_client_as(&surface.id()))
    }

    /// Sends a motion delta to the relative pointers of the client owning `over`.
    pub fn relative_motion(
        &mut self,
        over: Option<&wl_surface::WlSurface>,
        time: u32,
        delta: (f64, f64),
        unaccelerated: (f64, f64),
    ) {
        let (dx, dy) = delta;
        let (raw_x, raw_y) = unaccelerated;

        if dx == 0.0 && dy == 0.0 && raw_x == 0.0 && raw_y == 0.0 {
            return;
        }

        let Some(surface) = over else {
            return;
        };

        self.relative.retain(Resource::is_alive);
        let micros = u64::from(time) * MICROS_PER_MILLI;
        let high = (micros >> 32) as u32;
        let low = micros as u32;

        for pointer in &self.relative {
            if pointer.id().same_client_as(&surface.id()) {
                pointer.relative_motion(high, low, dx, dy, raw_x, raw_y);
            }
        }
    }
}
