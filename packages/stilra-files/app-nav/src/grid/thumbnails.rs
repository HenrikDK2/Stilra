use std::sync::atomic::Ordering;

use files_ops::{
    lanes::Priority,
    loader::Task,
    thumb::{Result, Scope},
};
use files_view::grid::{FLUSH_TOKEN, Flush, Job, MAX_MEMORY, TILE_TOKEN, View, admission};

use files_app_state::{App, Host};

mod ready;
mod submit;
pub mod video;

use ready::TileReadyImpl;
use submit::SubmitThumbnailsImpl;
use video::VideoImpl;

pub trait ThumbnailsImpl {
    fn queue_thumbnails(&mut self, now: u64);
    fn thumbnail_reply(&mut self, slot: usize, token: u64, result: Result);
    fn thumbnails_flushed(&mut self, result: std::io::Result<()>);
    fn finish_thumbnails_on_close(&mut self, now: u64) -> Option<u64>;
}

pub(super) trait Local {
    fn plan_thumbnails(&mut self, now: u64);
    fn flush_thumbnails(&mut self);
}

impl<D: Host> ThumbnailsImpl for App<D> {
    fn queue_thumbnails(&mut self, now: u64) {
        let limits = self.settings.grid.limits;

        if self.navigation.pending.is_some()
            || self.navigation.rescan
            || self.metadata_for_change && self.navigation.inflight_metadata
            || limits.scope == Scope::None
            || self.thumbnails.excluded
        {
            self.thumbnails.suspend();
            self.flush_thumbnails();
            return;
        }

        if self.thumbnails.video.due(now) {
            self.thumbnails.replan();
        }
        self.plan_thumbnails(now);
        self.queue_video();

        self.submit_thumbnails(now, limits);
    }

    /// A reply from the loader lanes, where one request is in flight, or from decoder `slot`.
    fn thumbnail_reply(&mut self, slot: usize, token: u64, result: Result) {
        let thumbs = &mut self.thumbnails;
        let Some(index) = thumbs
            .pending
            .iter()
            .position(|job| job.slot == slot && thumbs.slots.matches(slot, token))
        else {
            return;
        };
        let job = thumbs.pending.remove(index);

        if job.generation == thumbs.generation.load(Ordering::Relaxed) && thumbs.slots.current(slot)
        {
            self.tile_ready(job.id, result);
        }
    }

    fn thumbnails_flushed(&mut self, result: std::io::Result<()>) {
        if let Err(error) = result {
            self.thumbnails.flush = Flush::Failed;
            self.report(format!("Thumbnail cache: {error}"));
            return;
        }
        self.thumbnails.flush = Flush::Clean;
        self.trace.emit(format_args!("files-thumbnails-flushed"));
    }

    fn finish_thumbnails_on_close(&mut self, now: u64) -> Option<u64> {
        self.thumbnails.suspend();
        self.flush_thumbnails();
        let thumbs = &mut self.thumbnails;

        if matches!(thumbs.flush, Flush::Clean | Flush::Failed) {
            return None;
        }

        let due = *thumbs.close_due.get_or_insert(now + 300_000_000);
        (now < due).then_some(due)
    }
}

impl<D: Host> Local for App<D> {
    fn plan_thumbnails(&mut self, now: u64) {
        let entries = &self.list.entries;
        let viewport = self.layout.list;
        let scale = self.window.target.scale();
        let (width, height) = self.settings.grid.size();
        let size = (
            scale.physical(width) as usize,
            scale.physical(height) as usize,
        );
        let thumbs = &mut self.thumbnails;
        let scroll = self.list.scroll;

        if scroll != thumbs.last_scroll {
            thumbs.forward = scroll > thumbs.last_scroll;
            thumbs.last_scroll = scroll;
        }

        let screen = viewport.area().height;
        let visible = viewport.visible(entries.visible().len(), scroll);

        let ahead = if thumbs.forward || scroll == 0 {
            let end = viewport
                .visible(entries.visible().len(), scroll.saturating_add(screen))
                .end;
            visible.end..end.max(visible.end)
        } else {
            let start = viewport
                .visible(entries.visible().len(), scroll.saturating_sub(screen))
                .start;
            start.min(visible.start)..visible.start
        };
        let view = View { visible, ahead };

        let recency = (size != thumbs.size).then(|| thumbs.tiles.recency());

        if recency.is_some() {
            thumbs.suspend();
            thumbs.size = size;
        }

        if thumbs.view.as_ref() == Some(&view) {
            return;
        }

        thumbs
            .programs
            .retain(|id, index| view.visible.contains(index) && entries.visible()[*index] == *id);
        let count = 2 * (view.visible.len() + view.ahead.len());
        thumbs.jobs.clear();
        thumbs.video.jobs.clear();
        thumbs.video.retry = None;
        thumbs.slots.begin();
        let (mut pending_wanted, mut video_wanted) = (false, false);
        let generation = thumbs.generation.load(Ordering::Relaxed);

        for (range, priority) in [
            (view.visible.clone(), Priority::Visible),
            (view.ahead.clone(), Priority::Prefetch),
        ] {
            for &id in &entries.visible()[range] {
                let Some(lane) = admission::lane(entries, id, priority) else {
                    continue;
                };
                let video = lane == admission::Lane::Video;
                if thumbs.program(id) {
                    continue;
                }

                // perf-ok: at most four requests are in flight
                if thumbs.pending.iter().any(|job| {
                    job.id == id && job.generation == generation && thumbs.slots.want(job.slot)
                }) {
                    pending_wanted = true;
                } else if video && thumbs.video.running(id) {
                    video_wanted = true;
                } else if !thumbs.tiles.touch(id)
                    || thumbs.tiles.get(id).is_some_and(|tile| tile.size != size)
                {
                    if video {
                        thumbs.video.jobs.push_back(id);
                    } else {
                        thumbs.jobs.push_back((id, priority));
                    }
                }
            }
        }

        // Keep the wanted old renditions paintable until their replacements arrive.
        let retained_bytes = recency.map_or(0, |since| thumbs.tiles.keep_touched_tiles(since));
        let bytes = (count * size.0 * size.1 * 4).min(MAX_MEMORY);
        thumbs.tiles.resize(count, bytes.max(retained_bytes));

        if !pending_wanted {
            thumbs.cancel_pending();
        // opt-switch: owner=files since=2026-12-20
        } else if stilra_sys::opt!("files-thumb-cancel") {
            stilra_sys::opt_active!("files-thumb-cancel");
            thumbs.slots.cancel_unwanted();
        }

        if !video_wanted {
            thumbs.video.cancel();
        }

        thumbs.fill_start =
            matches!(thumbs.jobs.front(), Some((_, Priority::Visible))).then_some(now);
        thumbs.view = Some(view);
    }

    fn flush_thumbnails(&mut self) {
        if self.thumbnails.flush == Flush::Dirty
            && self.thumbnails.pending.is_empty()
            && self.thumbnails.video.pending.is_none()
            && self
                .lanes
                .load(FLUSH_TOKEN, None, Priority::Prefetch, Task::FlushThumbnails)
        {
            self.thumbnails.flush = Flush::Queued;
        }
    }
}
