//! `zwp_relative_pointer_manager_v1`: pointer motion deltas, sent also while a lock holds
//! the pointer in place.

use super::*;
use crate::handlers::user_data::Data;
use wayland_protocols::wp::relative_pointer::zv1::server::{
    zwp_relative_pointer_manager_v1 as manager, zwp_relative_pointer_v1 as relative,
};

pub(super) type RelativePointer = relative::ZwpRelativePointerV1;

/// Protocol timestamps are microseconds; motion arrives with millisecond times.
const MICROS_PER_MILLI: u64 = 1000;

pub(super) fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::ZwpRelativePointerManagerV1, _>(1, Data(()));
}

impl InputLock {
    /// Whether the client owning `surface` holds a relative pointer.
    pub(crate) fn has_relative(&self, surface: &wl_surface::WlSurface) -> bool {
        self.relative
            .iter()
            .any(|pointer| pointer.is_alive() && pointer.id().same_client_as(&surface.id()))
    }

    /// Sends a motion delta to the relative pointers of the client owning `over`.
    pub(super) fn relative_motion(
        &mut self,
        over: Option<&wl_surface::WlSurface>,
        time: u32,
        (dx, dy): (f64, f64),
        (raw_x, raw_y): (f64, f64),
    ) {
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
