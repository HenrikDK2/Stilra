//! `zwp_pointer_constraints_v1`: a lock holds the pointer in place and a confinement keeps
//! it inside the surface, while the pointer is over that surface. Regions and cursor
//! position hints are accepted and ignored: the whole surface counts.

use super::*;
use crate::user_data::Data;
use wayland_protocols::wp::pointer_constraints::zv1::server::{
    zwp_confined_pointer_v1 as confined, zwp_locked_pointer_v1 as locked,
    zwp_pointer_constraints_v1 as constraints,
};

use wm_seat_model::input_lock::Object;

pub(super) fn register(display: &DisplayHandle) {
    display.create_global::<State, constraints::ZwpPointerConstraintsV1, _>(1, Data(()));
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
