//! Nested host cursor. Outside capture the host draws the pointer, so the wm's cursor shape
//! is forwarded through the host's `wp_cursor_shape_v1` when it has one. While input is
//! captured the host cursor is hidden (null `wl_pointer.set_cursor`) and the wm draws its
//! own: see `overlay`.

use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, globals::GlobalList, protocol::wl_pointer,
};

use wayland_protocols::wp::cursor_shape::v1::client::{
    wp_cursor_shape_device_v1 as device, wp_cursor_shape_manager_v1 as manager,
};

use crate::state::State;

/// What the host pointer shows, as far as the wm last told it.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Sent {
    /// Nothing since the latest host `enter`: the host shows its own cursor.
    #[default]
    Nothing,
    /// A null cursor surface: the wm draws the cursor itself.
    Hidden,
    Shape(u32),
}

#[derive(Default)]
pub(crate) struct HostCursor {
    manager: Option<manager::WpCursorShapeManagerV1>,
    device: Option<device::WpCursorShapeDeviceV1>,
    pointer: Option<wl_pointer::WlPointer>,
    /// Serial of the host's latest pointer `enter`.
    serial: u32,
    sent: Sent,
}

impl HostCursor {
    pub(crate) fn bind(&mut self, globals: &GlobalList, queue: &QueueHandle<State>) {
        self.manager = globals.bind(queue, 1..=2, ()).ok();
    }

    /// The host created `pointer`.
    pub(crate) fn attach(&mut self, pointer: &wl_pointer::WlPointer, queue: &QueueHandle<State>) {
        self.pointer = Some(pointer.clone());
        self.device = self
            .manager
            .as_ref()
            .map(|manager| manager.get_pointer(pointer, queue, ()));
    }

    /// The host pointer entered the wm window with `serial`; the host forgets the cursor.
    pub(crate) fn entered(&mut self, serial: u32) {
        self.serial = serial;
        self.sent = Sent::Nothing;
    }

    /// Show `shape` on the host pointer, or hide it while `hidden` (the wm draws its own
    /// cursor then); sends only what the host does not already show.
    pub(crate) fn sync(&mut self, shape: u32, hidden: bool) {
        let wanted = if hidden {
            Sent::Hidden
        } else {
            Sent::Shape(shape)
        };

        if wanted == self.sent {
            return;
        }

        let sent = match wanted {
            Sent::Hidden => self.hide(),
            Sent::Shape(shape) => self.show(shape),
            Sent::Nothing => false,
        };

        if sent {
            self.sent = wanted;
        }
    }

    /// A null cursor surface hides the host cursor.
    fn hide(&self) -> bool {
        let Some(pointer) = &self.pointer else {
            return false;
        };

        pointer.set_cursor(self.serial, None, 0, 0);

        true
    }

    fn show(&self, shape: u32) -> bool {
        let (Some(device), Ok(value)) = (&self.device, device::Shape::try_from(shape)) else {
            return false;
        };

        // Version 1 hosts reject the two newest shapes.
        if device.version() < 2 && shape > 34 {
            return false;
        }

        device.set_shape(self.serial, value);

        true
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
