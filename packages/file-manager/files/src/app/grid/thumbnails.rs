use std::{
    collections::VecDeque,
    ffi::OsStr,
    ops::Range,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use files_core::{EntryId, Kind};
use files_ops::{
    lanes::Priority,
    loader::Task,
    thumb::{Request, Result, Scope, TileCache},
};

use super::super::App;

const TILE_TOKEN: u64 = u64::MAX - 12;
const FLUSH_TOKEN: u64 = u64::MAX - 13;
const MAX_MEMORY: usize = 64 * 1024 * 1024;

#[derive(PartialEq, Eq)]
struct View {
    visible: Range<usize>,
    ahead: Range<usize>,
}

struct Job {
    id: EntryId,
    generation: u64,
}

#[derive(Default, PartialEq, Eq)]
enum Flush {
    #[default]
    Clean,
    Dirty,
    Queued,
}

/// Viewport owns the wanted set. At most one thumbnail request is in the lanes.
#[derive(Default)]
pub(in super::super) struct Thumbnails {
    pub tiles: TileCache<EntryId>,
    view: Option<View>,
    jobs: VecDeque<(EntryId, Priority)>,
    pending: Option<Job>,
    generation: Arc<AtomicU64>,
    size: (usize, usize),
    last_scroll: i32,
    forward: bool,
    excluded: bool,
    revision: u64,
    flush: Flush,
    close_due: Option<u64>,
    fill_start: Option<u64>,
}

impl Thumbnails {
    pub fn replan(&mut self) {
        self.view = None;
    }

    pub fn invalidate(&mut self, id: EntryId) {
        self.tiles.remove(id);
        self.replan();

        if let Some(job) = &self.pending
            && job.id == id
        {
            self.cancel_pending();
        }
    }

    pub(super) fn reset(&mut self) {
        self.suspend();
        self.tiles = TileCache::default();
        self.excluded = false;
        self.revision = self.revision.wrapping_add(1);
    }

    fn suspend(&mut self) {
        self.replan();
        self.jobs.clear();
        self.fill_start = None;

        self.cancel_pending();
    }

    fn cancel_pending(&self) {
        if let Some(job) = &self.pending
            && job.generation == self.generation.load(Ordering::Relaxed)
        {
            self.generation.fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl App {
    pub fn queue_thumbnails(&mut self, now: u64) {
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

        self.plan_thumbnails(now);
        let thumbs = &mut self.thumbnails;

        if thumbs.pending.is_some() || thumbs.flush == Flush::Queued {
            return;
        }

        if !matches!(thumbs.jobs.front(), Some((_, Priority::Visible)))
            && let Some(start) = thumbs.fill_start
        {
            if self.window.awaiting_frame || !self.damage.is_empty() {
                return;
            }

            thumbs.fill_start = None;
            self.trace.emit(format_args!(
                "files-thumbnails-filled ns={}",
                now.saturating_sub(start)
            ));
        }

        let Some(&(id, priority)) = thumbs.jobs.front() else {
            self.flush_thumbnails();
            return;
        };

        let Some(name) = self.list.entries.name(id) else {
            thumbs.replan();
            return;
        };

        let directory = self.navigation.history.path();
        let generation = thumbs.generation.load(Ordering::Relaxed);
        let queued = self.lanes.load(
            TILE_TOKEN,
            self.mounts.device(directory),
            priority,
            Task::Thumbnail(Request {
                path: directory.join(name),
                size: thumbs.size,
                limits,
                policy_revision: thumbs.revision,
                generation,
                active_generation: thumbs.generation.clone(),
            }),
        );

        if queued {
            thumbs.jobs.pop_front();
            thumbs.pending = Some(Job { id, generation });
            thumbs.flush = Flush::Dirty;
        }
    }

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

        let count = 2 * (view.visible.len() + view.ahead.len());
        thumbs.jobs.clear();
        let mut pending_wanted = false;
        let generation = thumbs.generation.load(Ordering::Relaxed);

        for (range, priority) in [
            (view.visible.clone(), Priority::Visible),
            (view.ahead.clone(), Priority::Prefetch),
        ] {
            for &id in &entries.visible()[range] {
                if entries.kind(id) != Some(Kind::File)
                    || !entries.name(id).is_some_and(preview_name)
                {
                    continue;
                }

                if thumbs
                    .pending
                    .as_ref()
                    .is_some_and(|job| job.id == id && job.generation == generation)
                {
                    pending_wanted = true;
                } else if !thumbs.tiles.touch(id)
                    || thumbs.tiles.get(id).is_some_and(|tile| tile.size != size)
                {
                    thumbs.jobs.push_back((id, priority));
                }
            }
        }

        // Keep the wanted old renditions paintable until their replacements arrive.
        let retained_bytes = recency.map_or(0, |since| thumbs.tiles.keep_touched_tiles(since));
        let bytes = (count * size.0 * size.1 * 4).min(MAX_MEMORY);
        thumbs.tiles.resize(count, bytes.max(retained_bytes));

        if !pending_wanted {
            thumbs.cancel_pending();
        }

        thumbs.fill_start =
            matches!(thumbs.jobs.front(), Some((_, Priority::Visible))).then_some(now);
        thumbs.view = Some(view);
    }

    pub fn thumbnail_reply(&mut self, result: Result) {
        let thumbs = &mut self.thumbnails;
        let Some(job) = thumbs.pending.take() else {
            return;
        };

        if job.generation != thumbs.generation.load(Ordering::Relaxed) {
            return;
        }

        match result {
            Result::Finished(ready) => {
                if let Some(ready) = &ready {
                    self.trace.emit(format_args!(
                        "files-thumbnail hit={} ns={}",
                        u8::from(ready.hit),
                        ready.elapsed
                    ));
                    let viewport = self.layout.list;
                    let visible = self.list.entries.visible();

                    for index in viewport.visible(visible.len(), self.list.scroll) {
                        if visible[index] == job.id {
                            let tile = viewport.cell(index, self.list.scroll);
                            self.damage.add(tile.intersection(viewport.area()));
                            break;
                        }
                    }
                }

                thumbs.tiles.insert(job.id, ready.map(|ready| ready.tile));
            }
            Result::Excluded => {
                thumbs.excluded = true;
                thumbs.tiles = TileCache::default();
                self.damage.add(self.layout.list.area());
            }
            Result::Cancelled => {}
        }
    }

    fn flush_thumbnails(&mut self) {
        if self.thumbnails.flush == Flush::Dirty
            && self.thumbnails.pending.is_none()
            && self
                .lanes
                .load(FLUSH_TOKEN, None, Priority::Prefetch, Task::FlushThumbnails)
        {
            self.thumbnails.flush = Flush::Queued;
        }
    }

    pub fn thumbnails_flushed(&mut self) {
        self.thumbnails.flush = Flush::Clean;
        self.trace.emit(format_args!("files-thumbnails-flushed"));
    }

    pub fn finish_thumbnails_on_close(&mut self, now: u64) -> Option<u64> {
        self.thumbnails.suspend();
        self.flush_thumbnails();
        let thumbs = &mut self.thumbnails;

        if thumbs.flush == Flush::Clean {
            return None;
        }

        let due = *thumbs.close_due.get_or_insert(now + 300_000_000);

        (now < due).then_some(due)
    }
}

fn preview_name(name: &OsStr) -> bool {
    let path = Path::new(name);

    if stilra_desktop::is_app_image(path) {
        return true;
    }

    let Some(extension) = path.extension() else {
        return false;
    };

    [
        "png", "jpg", "jpeg", "jfif", "ppm", "pgm", "pnm", "gif", "bmp", "ico", "webp", "tif",
        "tiff", "svg",
    ]
    .iter()
    .any(|format| {
        extension
            .as_encoded_bytes()
            .eq_ignore_ascii_case(format.as_bytes())
    })
}
