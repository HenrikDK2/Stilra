//! The cursor image clients and the compositor pick.

use crate::state::State;
use crate::state::contracts::SeatCursorShapeState;
use crate::trace::{Event, protocol::ProtocolEvent};
use wayland_server::Resource;
use wayland_server::protocol::wl_pointer;
use wm_core::layout::Rect;
use wm_input::cursor::DEFAULT;

impl SeatCursorShapeState for State {
    /// Show `shape` and record it; the next frame draws the new image.
    #[inline]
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

    /// A new cursor image can move the cursor between its plane and composition:
    /// damage one pixel so the next frame replans (a no-op without the planner).
    #[inline]
    fn cursor_image_changed(&mut self) {
        if self.direct.planes.is_some() {
            self.dirty.add(Rect::new(0, 0, 1, 1));
        }
    }
}
