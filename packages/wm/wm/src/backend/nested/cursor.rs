//! Nested: the host compositor draws the pointer, so the wm's cursor shape is
//! forwarded through the host's `wp_cursor_shape_v1` when it has one.

use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, globals::GlobalList, protocol::wl_pointer,
};

use wayland_protocols::wp::cursor_shape::v1::client::{
    wp_cursor_shape_device_v1 as device, wp_cursor_shape_manager_v1 as manager,
};

use crate::state::State;

#[derive(Default)]
pub(crate) struct HostCursor {
    manager: Option<manager::WpCursorShapeManagerV1>,
    device: Option<device::WpCursorShapeDeviceV1>,
    /// Serial of the host's latest pointer `enter`.
    serial: u32,
    /// Shape last sent since that `enter`; 0 for none.
    sent: u32,
}

impl HostCursor {
    pub(crate) fn bind(&mut self, globals: &GlobalList, queue: &QueueHandle<State>) {
        self.manager = globals.bind(queue, 1..=2, ()).ok();
    }

    /// The host created `pointer`.
    pub(crate) fn attach(&mut self, pointer: &wl_pointer::WlPointer, queue: &QueueHandle<State>) {
        self.device = self
            .manager
            .as_ref()
            .map(|manager| manager.get_pointer(pointer, queue, ()));
    }

    /// The host pointer entered the wm window with `serial`; the host forgets the shape.
    pub(crate) fn entered(&mut self, serial: u32) {
        self.serial = serial;
        self.sent = 0;
    }

    /// Send `shape` unless the host already shows it.
    pub(crate) fn sync(&mut self, shape: u32) {
        if shape == self.sent {
            return;
        }

        let (Some(device), Ok(value)) = (&self.device, device::Shape::try_from(shape)) else {
            return;
        };

        // Version 1 hosts reject the two newest shapes.
        if device.version() < 2 && shape > 34 {
            return;
        }

        device.set_shape(self.serial, value);
        self.sent = shape;
    }
}

impl Dispatch<manager::WpCursorShapeManagerV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &manager::WpCursorShapeManagerV1,
        _: manager::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<device::WpCursorShapeDeviceV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &device::WpCursorShapeDeviceV1,
        _: device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
