//! `ext_image_copy_capture_cursor_session_v1` metadata of the output source.

use wayland_protocols::ext::image_copy_capture::v1::server::ext_image_copy_capture_cursor_session_v1::ExtImageCopyCaptureCursorSessionV1 as CursorObject;
use wayland_server::Resource;
use wm_capture::{cursor::Placed, policy::Verdict};


/// What a cursor session last told its client.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Sent {
    position: (i32, i32),
    hotspot: (u32, u32),
}

/// One `ext_image_copy_capture_cursor_session_v1` of the output source.
pub struct CursorSession {
    pub id: u32,
    pub object: CursorObject,
    pub source: crate::Source,
    /// Last report; `None` until `enter`.
    pub sent: Option<Sent>,
    /// Cached policy verdict keyed by `(policy_gen, denied, conn_allowed, has_portal)`.
    pub cached_verdict: Option<((u64, bool, bool, bool), Verdict)>,
}

impl CursorSession {
    pub fn new(id: u32, object: CursorObject, source: crate::Source) -> Self {
        Self {
            id,
            object,
            source,
            sent: None,
            cached_verdict: None,
        }
    }

    /// Report the cursor; nothing when unchanged. `enter` carries the hotspot,
    /// a new image with another hotspot sends it again.
    pub fn report(&mut self, placed: Option<&Placed>) {
        if !self.object.is_alive() {
            return;
        }

        let now = placed.map(|placed| Sent {
            position: placed.hotspot_position(),
            hotspot: placed.image.hotspot,
        });

        if now == self.sent {
            return;
        }

        match (self.sent, now) {
            (None, Some(now)) => {
                self.object.enter();
                self.send_hotspot(now);
                self.object.position(now.position.0, now.position.1);
            }
            (Some(before), Some(now)) => {
                if before.hotspot != now.hotspot {
                    self.send_hotspot(now);
                }

                if before.position != now.position {
                    self.object.position(now.position.0, now.position.1);
                }
            }
            (Some(_), None) => self.object.leave(),
            (None, None) => {}
        }

        self.sent = now;
    }

    fn send_hotspot(&self, sent: Sent) {
        self.object
            .hotspot(sent.hotspot.0 as i32, sent.hotspot.1 as i32);
    }
}
