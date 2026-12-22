use super::{Event, Rect, Slot, State, request};

impl State {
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
