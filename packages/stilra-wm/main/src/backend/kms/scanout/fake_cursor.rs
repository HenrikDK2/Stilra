use super::{CursorImage, Event, Rect, Slot, State, request};
use crate::prelude::*;

impl State {
    /// The cursor sprite of fake-device frames.
    pub(super) fn fake_cursor(&self) -> CursorImage {
        // The plane buffer has the device's cursor size, whatever the image size.
        let side = self
            .direct
            .planes
            .as_ref()
            .and_then(|planner| planner.cursor_buffer_size())
            .unwrap_or((64, 64));

        CursorImage {
            fb: 1000,
            rect: self.kms_cursor_rect(side),
        }
    }

    pub(in crate::backend::kms) fn kms_cursor_rect(&self, size: (i32, i32)) -> Rect {
        let hotspot = self.pointer.cursor.image().hotspot;
        self.on_monitor(Rect::new(
            self.pointer.hover.position.0 as i32 - hotspot.0 as i32,
            self.pointer.hover.position.1 as i32 - hotspot.1 as i32,
            size.0,
            size.1,
        ))
    }

    pub(in crate::backend::kms) fn fake_cursor_attached(&self) -> bool {
        let Some(scanout) = self.direct.scanout.as_ref() else {
            return false;
        };

        let Some(plane) = scanout.plane(Slot::Cursor) else {
            return false;
        };

        scanout.request.iter().any(|entry| {
            entry.plane == plane.id && entry.prop == request::Prop::FbId && entry.value != 0
        })
    }

    /// Moves an attached fake cursor plane without rebuilding other planes.
    pub(in crate::backend::kms) fn move_fake_cursor_plane(&mut self, rect: Rect) -> bool {
        let Some(scanout) = self.direct.scanout.as_mut().filter(|s| s.fake.is_some()) else {
            return false;
        };

        let Some(plane) = scanout.plane(Slot::Cursor) else {
            return false;
        };

        let mut attached = false;

        for assignment in scanout.request.iter_mut().filter(|a| a.plane == plane.id) {
            match assignment.prop {
                request::Prop::CrtcX => {
                    assignment.value = rect.x as i64 as u64;
                    attached = true;
                }
                request::Prop::CrtcY => assignment.value = rect.y as i64 as u64,
                _ => {}
            }
        }

        if attached {
            self.trace
                .push(Event::Number("kms-cursor-x", rect.x as i64 as u64));
        }

        attached
    }
}
