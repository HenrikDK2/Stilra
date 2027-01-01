//! `zwp_relative_pointer_manager_v1`: pointer motion deltas, sent also while a lock holds
//! the pointer in place.

use super::*;
use crate::user_data::Data;
use wayland_protocols::wp::relative_pointer::zv1::server::{
    zwp_relative_pointer_manager_v1 as manager, zwp_relative_pointer_v1 as relative,
};

pub(super) fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::ZwpRelativePointerManagerV1, _>(1, Data(()));
}

/// Most relative pointer objects one client may hold at once.
pub(crate) const MAX_RELATIVE_POINTERS_PER_CLIENT: usize = 64;

global!(manager::ZwpRelativePointerManagerV1);

requests!(
    manager::ZwpRelativePointerManagerV1,
    Data<()>,
    |state, manager, request, _data, init| {
        if let manager::Request::GetRelativePointer { id, .. } = request {
            let object = init.init(id, Data(()));
            state.pointer.lock.relative.retain(Resource::is_alive);
            let count = state
                .pointer
                .lock
                .relative
                .iter()
                .filter(|pointer| pointer.id().same_client_as(&object.id()))
                .count();
            if count >= MAX_RELATIVE_POINTERS_PER_CLIENT {
                manager.post_error(0u32, "too many relative pointers");
                return;
            }
            state.pointer.lock.relative.push(object);
        }
    }
);

impl Dispatch<relative::ZwpRelativePointerV1, Data<()>> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        object: &relative::ZwpRelativePointerV1,
        request: relative::Request,
        data: &Data<()>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        crate::handlers::pending::note(state, object, data, request.opcode());
    }

    fn destroyed(
        state: &mut Self,
        _: wayland_server::backend::ClientId,
        object: &relative::ZwpRelativePointerV1,
        _: &Data<()>,
    ) {
        state.pointer.lock.relative.retain(|known| known != object);
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
