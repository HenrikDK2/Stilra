//! `wp_cursor_shape_v1`: clients name a cursor, the wm draws it from the cursor theme.

use crate::handlers::*;
use crate::user_data::Data;
use wayland_protocols::wp::cursor_shape::v1::server::{
    wp_cursor_shape_device_v1 as device, wp_cursor_shape_manager_v1 as manager,
};
use wm_trace_model::Event;
use wm_trace_model::protocol::ProtocolEvent;

use wm_links::contracts::SeatCursorShapeState as _;

/// Private helpers of [`State`] for this module.
pub trait SeatCursorShapeLocalState: Sized {
    fn request_shape(
        &mut self,
        object: &device::WpCursorShapeDeviceV1,
        pointer: Option<&wl_pointer::WlPointer>,
        shape: WEnum<device::Shape>,
    );
}

impl SeatCursorShapeLocalState for State {
    fn request_shape(
        &mut self,
        object: &device::WpCursorShapeDeviceV1,
        pointer: Option<&wl_pointer::WlPointer>,
        shape: WEnum<device::Shape>,
    ) {
        let value = u32::from(shape);
        let newest = if object.version() >= 2 { 36 } else { 34 };

        if !(1..=newest).contains(&value) {
            object.post_error(device::Error::InvalidShape, "unknown cursor shape");
            return;
        }

        // Only the client under the pointer picks the cursor.
        if pointer.is_some_and(|pointer| self.pointer_focused(pointer)) {
            self.trace
                .push(Event::Protocol(ProtocolEvent::PointerCursor("shape")));
            self.set_cursor_shape(value);
        }
    }
}

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::WpCursorShapeManagerV1, _>(2, Data(()));
}

global!(manager::WpCursorShapeManagerV1);

requests!(
    manager::WpCursorShapeManagerV1,
    Data<()>,
    |_state, _manager, req, _data, init| {
        match req {
            manager::Request::GetPointer {
                cursor_shape_device,
                pointer,
            } => {
                init.init(cursor_shape_device, Data(Some(pointer)));
            }
            manager::Request::GetTabletToolV2 {
                cursor_shape_device,
                ..
            } => {
                // No tablet support: the device exists but never has pointer focus.
                init.init(
                    cursor_shape_device,
                    Data(Option::<wl_pointer::WlPointer>::None),
                );
            }
            _ => {}
        }
    }
);

requests!(
    device::WpCursorShapeDeviceV1,
    Data<Option<wl_pointer::WlPointer>>,
    |state, object, req, pointer, _init| {
        if let device::Request::SetShape { shape, .. } = req {
            state.request_shape(object, pointer.as_ref(), shape);
        }
    }
);
