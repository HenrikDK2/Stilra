use std::{
    collections::{HashMap, VecDeque},
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use files_core::EntryId;
use files_ops::{
    lanes::Priority,
    loader::Task,
    thumb::{Request, Result, Scope, TileCache},
};

use super::super::App;

mod admission;
pub(in crate::app) use admission::companion_program;
mod ready;
mod video;
use video::Video;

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
    /// Decoder lane of a parallel request; zero through the loader lanes.
    slot: usize,
}

#[derive(Default, PartialEq, Eq)]
enum Flush {
    #[default]
    Clean,
    Dirty,
    Queued,
}

/// Viewport owns the wanted set. One thumbnail request is in the lanes, or one per decoder
/// lane with `files-thumb-parallel`.
#[derive(Default)]
pub(in super::super) struct Thumbnails {
    pub tiles: TileCache<EntryId>,
    // Only visible, content-identified programs lacking artwork.
    programs: HashMap<EntryId, usize>,
    view: Option<View>,
    jobs: VecDeque<(EntryId, Priority)>,
    pending: Vec<Job>,
    video: Video,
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
    pub fn program(&self, id: EntryId) -> bool {
        self.programs.contains_key(&id)
    }

    pub fn has_previews(&self) -> bool {
        !self.programs.is_empty() || self.tiles.has_tiles()
    }

    pub fn replan(&mut self) {
        self.view = None;
    }

    pub fn invalidate(&mut self, id: EntryId) {
        self.tiles.remove(id);
        self.programs.remove(&id);
        self.replan();

        if self.pending.iter().any(|job| job.id == id) {
            self.cancel_pending();
        }

        if self.video.running(id) {
            self.video.cancel();
        }
    }

    pub(super) fn reset(&mut self) {
        self.suspend();
        self.tiles = TileCache::default();
        self.programs.clear();
        self.excluded = false;
        self.revision = self.revision.wrapping_add(1);
    }

    fn suspend(&mut self) {
        self.replan();
        self.jobs.clear();
        self.fill_start = None;
        self.video.clear();

        self.cancel_pending();
    }

    fn cancel_pending(&self) {
        let current = self.generation.load(Ordering::Relaxed);

        if self.pending.iter().any(|job| job.generation == current) {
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
        self.queue_video();

        let slots = self.lanes.tile_slots();
        let limit = slots.max(1);

        loop {
            let thumbs = &mut self.thumbnails;

            if thumbs.pending.len() >= limit || thumbs.flush == Flush::Queued {
                return;
            }

            if !matches!(thumbs.jobs.front(), Some((_, Priority::Visible)))
                && let Some(start) = thumbs.fill_start
            {
                // Prefetch waits for the visible tiles still decoding.
                if !thumbs.pending.is_empty()
                    || self.window.awaiting_frame
                    || !self.damage.is_empty()
                {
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

            let slot = (0..limit)
                .find(|slot| thumbs.pending.iter().all(|job| job.slot != *slot))
                .unwrap_or(0);
            let directory = self.navigation.history.path();
            let generation = thumbs.generation.load(Ordering::Relaxed);
            let request = Request {
                slot,
                path: directory.join(name),
                size: thumbs.size,
                limits,
                policy_revision: thumbs.revision,
                generation,
                active_generation: thumbs.generation.clone(),
            };
            let queued = if slots > 0 {
                self.lanes.tile(request)
            } else {
                self.lanes.load(
                    TILE_TOKEN,
                    self.mounts.device(directory),
                    priority,
                    Task::Thumbnail(request),
                )
            };

            if !queued {
                return;
            }

            thumbs.jobs.pop_front();
            thumbs.pending.push(Job {
                id,
                generation,
                slot,
            });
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

        thumbs
            .programs
            .retain(|id, index| view.visible.contains(index) && entries.visible()[*index] == *id);
        let count = 2 * (view.visible.len() + view.ahead.len());
        thumbs.jobs.clear();
        thumbs.video.jobs.clear();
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

                if thumbs
                    .pending
                    .iter()
                    .any(|job| job.id == id && job.generation == generation)
                {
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
        }

        if !video_wanted {
            thumbs.video.cancel();
        }

        thumbs.fill_start =
            matches!(thumbs.jobs.front(), Some((_, Priority::Visible))).then_some(now);
        thumbs.view = Some(view);
    }

    /// A reply from the loader lanes, where one request is in flight, or from decoder `slot`.
    pub fn thumbnail_reply(&mut self, slot: Option<usize>, result: Result) {
        let thumbs = &mut self.thumbnails;
        let Some(index) = thumbs
            .pending
            .iter()
            .position(|job| slot.is_none_or(|slot| job.slot == slot))
        else {
            return;
        };
        let job = thumbs.pending.remove(index);

        if job.generation == thumbs.generation.load(Ordering::Relaxed) {
            self.tile_ready(job.id, result);
        }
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
