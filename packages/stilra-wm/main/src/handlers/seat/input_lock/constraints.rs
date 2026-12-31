//! `zwp_pointer_constraints_v1`: a lock holds the pointer in place and a confinement keeps
//! it inside the surface, while the pointer is over that surface. Regions and cursor
//! position hints are accepted and ignored: the whole surface counts.

use super::*;
use crate::handlers::user_data::Data;
use wayland_protocols::wp::pointer_constraints::zv1::server::{
    zwp_confined_pointer_v1 as confined, zwp_locked_pointer_v1 as locked,
    zwp_pointer_constraints_v1 as constraints,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Locked,
    Confined,
}

enum Object {
    Locked(locked::ZwpLockedPointerV1),
    Confined(confined::ZwpConfinedPointerV1),
}

impl Object {
    fn is_alive(&self) -> bool {
        match self {
            Self::Locked(object) => object.is_alive(),
            Self::Confined(object) => object.is_alive(),
        }
    }

    fn id(&self) -> wayland_server::backend::ObjectId {
        match self {
            Self::Locked(object) => object.id(),
            Self::Confined(object) => object.id(),
        }
    }

    fn kind(&self) -> Kind {
        match self {
            Self::Locked(_) => Kind::Locked,
            Self::Confined(_) => Kind::Confined,
        }
    }

    /// Sends `locked`/`confined` when `active`, else `unlocked`/`unconfined`.
    fn announce(&self, active: bool) {
        match (self, active) {
            (Self::Locked(object), true) => object.locked(),
            (Self::Locked(object), false) => object.unlocked(),
            (Self::Confined(object), true) => object.confined(),
            (Self::Confined(object), false) => object.unconfined(),
        }
    }
}

pub(super) struct Constraint {
    object: Object,
    surface: wl_surface::WlSurface,
    /// A oneshot constraint never activates again once deactivated.
    oneshot: bool,
    active: bool,
    spent: bool,
}

pub(super) fn register(display: &DisplayHandle) {
    display.create_global::<State, constraints::ZwpPointerConstraintsV1, _>(1, Data(()));
}

impl InputLock {
    /// Activates the constraint of the surface under the pointer and deactivates the rest.
    pub(super) fn sync_constraints(&mut self, over: Option<&wl_surface::WlSurface>) {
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

    pub(super) fn active_constraint(&self) -> Option<Kind> {
        self.constraints
            .iter()
            .find(|c| c.active)
            .map(|c| c.object.kind())
    }

    fn add_constraint(&mut self, object: Object, surface: wl_surface::WlSurface, oneshot: bool) {
        self.constraints.push(Constraint {
            object,
            surface,
            oneshot,
            active: false,
            spent: false,
        });
    }

    fn remove_constraint(&mut self, id: &wayland_server::backend::ObjectId) {
        self.constraints.retain(|c| &c.object.id() != id);
    }
}

global!(constraints::ZwpPointerConstraintsV1);

requests!(
    constraints::ZwpPointerConstraintsV1,
    Data<()>,
    |state, manager, request, _data, init| {
        let (surface, lifetime) = match &request {
            constraints::Request::LockPointer {
                surface, lifetime, ..
            }
            | constraints::Request::ConfinePointer {
                surface, lifetime, ..
            } => (surface.clone(), *lifetime),
            _ => return,
        };

        let taken = state
            .pointer
            .lock
            .constraints
            .iter()
            .any(|c| c.surface == surface && !c.spent && c.object.is_alive());

        if taken {
            manager.post_error(
                constraints::Error::AlreadyConstrained,
                "surface already has a pointer constraint",
            );
            return;
        }

        let oneshot = lifetime != WEnum::Value(constraints::Lifetime::Persistent);

        let object = match request {
            constraints::Request::LockPointer { id, .. } => Object::Locked(init.init(id, Data(()))),
            constraints::Request::ConfinePointer { id, .. } => {
                Object::Confined(init.init(id, Data(())))
            }
            _ => return,
        };

        state.pointer.lock.add_constraint(object, surface, oneshot);

        state.input_lock_geometry();
    }
);

requests!(
    locked::ZwpLockedPointerV1,
    Data<()>,
    |state, object, request, _data, _init| {
        match request {
            locked::Request::Destroy => state.pointer.lock.remove_constraint(&object.id()),
            // The hint is not used to warp the pointer; the trace shows it for tests.
            locked::Request::SetCursorPositionHint {
                surface_x,
                surface_y,
            } => state.trace.push(crate::trace::Event::Text(
                format!("pointer-hint {} {}", surface_x as i32, surface_y as i32).into(),
            )),
            _ => {}
        }
    }
);

requests!(
    confined::ZwpConfinedPointerV1,
    Data<()>,
    |state, object, request, _data, _init| {
        if let confined::Request::Destroy = request {
            state.pointer.lock.remove_constraint(&object.id());
        }
    }
);
