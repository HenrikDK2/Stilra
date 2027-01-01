//! Switch sources while preserving stream ownership and output initialization.
use super::ShareSource;
use super::State;
use super::WmShareSessionV1;
use super::WmShareSourceV1;
use super::session;
use crate::capture::WindowIntake as _;
use crate::handlers::ShareSessions as _;
use crate::state::access::AccessState as _;
use crate::user_data::Data;
use wayland_server::Resource;

pub(super) trait SessionRetarget {
    fn retarget(&mut self, object: &WmShareSessionV1, id: u32, source: &WmShareSourceV1);
}

impl SessionRetarget for State {
    fn retarget(&mut self, object: &WmShareSessionV1, id: u32, source: &WmShareSourceV1) {
        let Some(new) = source.data::<Data<ShareSource>>().map(|d| d.0.clone()) else {
            return;
        };

        if matches!(new, ShareSource::Thumbnail { .. } | ShareSource::Still(_)) {
            object.post_error(
                session::Error::BadSource,
                "retarget to a thumbnail or still",
            );
            return;
        }

        let content = new.content().clone();

        let resolved = self.resolve(&content);
        let read_frame = self.capture.reads_frame();

        let Some(stream) = self.capture.stream_mut(id) else {
            return;
        };

        // A switchable stream stays switchable after replacing its source.
        let source = match stream.source {
            ShareSource::Switchable(_) => ShareSource::Switchable(Box::new(content)),
            _ => content,
        };

        let old_window = stream.window.take();
        let window = old_window.is_some() || source.window().is_some();
        stream.retarget(source, resolved);

        if let Some(old_window) = old_window {
            self.capture.jobs.release(&self.sync.poll, old_window);
        }

        if window {
            self.mark_captured();
        }

        // A window-only stream kept no output image. Initialize it before this
        // retarget can publish a frame, including on an otherwise idle desktop.
        if !read_frame && self.capture.reads_frame() {
            self.capture.invalidate_frame();
            self.dirty.add(self.bounds());
        }
    }
}
