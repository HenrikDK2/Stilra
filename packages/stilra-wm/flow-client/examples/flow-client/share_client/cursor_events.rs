//! Cursor events of metadata streams, listed for `poll`.
use super::{Portal, protocol::wm_share_session_v1 as session};

impl Portal {
    /// `cursor:NAME:X,Y,SERIAL` and `cursor-image:NAME:WxH:HX,HY:SERIAL`.
    pub(super) fn note_cursor(&mut self, name: &str, event: &session::Event) {
        let token = match event {
            session::Event::Cursor { x, y, image_serial } => {
                format!("cursor:{name}:{x},{y},{image_serial}")
            }
            session::Event::CursorImage {
                width,
                height,
                hotspot_x,
                hotspot_y,
                serial,
                ..
            } => format!("cursor-image:{name}:{width}x{height}:{hotspot_x},{hotspot_y}:{serial}"),
            _ => return,
        };

        self.events.push(token);
    }
}
