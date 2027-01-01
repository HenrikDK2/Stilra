//! `wp_cursor_shape_v1`: clients name a cursor, the wm draws it from the cursor theme.

use crate::{
    handlers::*,
    render::planes::scene::PlanesSceneState as _,
    trace::{Event, protocol::ProtocolEvent},
    user_data::Data,
};
use wayland_protocols::wp::cursor_shape::v1::server::{
    wp_cursor_shape_device_v1 as device, wp_cursor_shape_manager_v1 as manager,
};
use wm_input::cursor::DEFAULT;

/// Behaviour of [`State`] for this module.
pub(crate) trait SeatCursorShapeState: Sized {
    /// Show `shape` and record it; the next frame draws the new image.
    fn set_cursor_shape(&mut self, shape: u32);

    /// The surface under the pointer is gone: show the default cursor until
    /// the pointer enters another surface.
    fn cursor_cleanup(&mut self);

    fn pointer_focused(&self, pointer: &wl_pointer::WlPointer) -> bool;
}

impl SeatCursorShapeState for State {
    /// Show `shape` and record it; the next frame draws the new image.
    fn set_cursor_shape(&mut self, shape: u32) {
        if !self.pointer.cursor.set(shape) {
            return;
        }

        self.cursor_image_changed();
        let image = self.pointer.cursor.image();

        let event = ProtocolEvent::CursorShape {
            shape,
            size: (image.width, image.height),
            hotspot: image.hotspot,
        };

        self.trace.push(Event::Protocol(event));
    }

    /// The surface under the pointer is gone: show the default cursor until
    /// the pointer enters another surface.
    fn cursor_cleanup(&mut self) {
        if self
            .pointer
            .hover
            .over
            .as_ref()
            .is_some_and(|over| !over.is_alive())
        {
            self.set_cursor_shape(DEFAULT);
        }
    }

    fn pointer_focused(&self, pointer: &wl_pointer::WlPointer) -> bool {
        self.pointer
            .hover
            .over
            .as_ref()
            .is_some_and(|over| over.id().same_client_as(&pointer.id()))
    }
}

/// Private helpers of [`State`] for this module.
trait SeatCursorShapeLocalState: Sized {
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
