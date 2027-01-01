//! Video frame request orchestration on `App`.

use files_ops::thumb::{Request, Result};

use files_app_state::{App, Host};

use super::{Job, ready::TileReadyImpl};

pub trait VideoImpl {
    fn queue_video(&mut self);
    fn video_reply(&mut self, result: Result);
}

impl<D: Host> VideoImpl for App<D> {
    fn queue_video(&mut self) {
        let limits = self.settings.grid.limits;
        let thumbs = &mut self.thumbnails;

        let Some(id) = thumbs.next_video() else {
            return;
        };

        let Some(path) = self.list.entries.path(self.navigation.history.path(), id) else {
            thumbs.replan();
            return;
        };

        let generation = thumbs.video.current();
        let request = Request {
            slot: 0,
            path,
            size: thumbs.size,
            limits,
            policy_revision: thumbs.revision,
            generation,
            active_generation: thumbs.video.generation.clone(),
        };

        if self.lanes.video(request) {
            thumbs.video.jobs.pop_front();
            thumbs.video.pending = Some(Job {
                id,
                generation,
                slot: 0,
            });
            thumbs.flush = super::Flush::Dirty;
        }
    }

    fn video_reply(&mut self, result: Result) {
        let thumbs = &mut self.thumbnails;
        let Some(job) = thumbs.video.pending.take() else {
            return;
        };

        if job.generation == thumbs.video.current() {
            self.tile_ready(job.id, result);
        }
    }
}

#[test]
fn earliest_retry_expires_once_and_navigation_cancels_it() {
    let mut video = files_view::grid::Video::default();
    video.defer(40);
    video.defer(12);
    video.defer(50);
    assert!(!video.due(11));
    assert!(video.due(12));
    assert!(!video.due(50));
    video.defer(60);
    video.clear();
    assert!(!video.due(65));
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn delayed_flush_keeps_video_work_until_acknowledged() {
    use files_view::grid::{Flush, Thumbnails};
    let mut thumbs = Thumbnails {
        flush: Flush::Queued,
        ..Default::default()
    };
    thumbs.reset();
    let mut entries = files_core::Entries::default();
    let id = entries
        .push("movie.mp4".as_ref(), files_core::Kind::File)
        .unwrap();
    thumbs.video.jobs.push_back(id);
    assert!(thumbs.next_video().is_none());
    thumbs.flush = Flush::Clean;
    assert_eq!(thumbs.next_video(), Some(id));
}
